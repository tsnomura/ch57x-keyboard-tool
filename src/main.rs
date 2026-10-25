mod capture;
mod config;
mod keyboard;
mod options;
mod parse;

use std::io::{BufReader, Read, StdinLock};

use crate::config::{Config, KeyboardModel};
use crate::keyboard::{
    k884x, k8890, k8850_4x4, Keyboard, KnobAction, MediaCode, Modifier,
    WellKnownCode,
};
use crate::options::{Command, LedCommand, TestLedCommand};
use crate::{keyboard::Key, options::Options};

use anyhow::{Result, anyhow, ensure};
use hidapi::{DeviceInfo, HidApi, HidDevice};
use indoc::indoc;
use itertools::Itertools;
use log::debug;
use options::{ConfigParams, DevelOptions};

use anyhow::Context as _;
use clap::Parser as _;
use strum::EnumMessage as _;
use strum::IntoEnumIterator as _;

fn main() -> Result<()> {
    env_logger::init();
    let options = Options::parse();

    match options.command {
        Command::ShowKeys => {
            println!("Modifiers: ");
            for m in Modifier::iter() {
                println!(" - {}", m.get_serializations().iter().join(" / "));
            }

            println!();
            println!("Keys:");
            for c in WellKnownCode::iter() {
                println!(" - {c}");
            }

            println!();
            println!("Custom key syntax (use decimal code): <110>");

            println!();
            println!("Media keys:");
            for c in MediaCode::iter() {
                println!(" - {}", c.get_serializations().iter().join(" / "));
            }

            println!();
            println!("Mouse actions:");
            println!(" - wheel(-100)");
            println!(" - click(left+right)");
            println!(" - move(5,0)");
            println!(" - drag(left+right,0,5)");
        }

        Command::Validate(params) => {
            let config: Config = load_config(&params)
                .context("load mapping config")?;
            let _ = config.render().context("render mappings config")?;
            println!("config is valid 👌")
        }

        Command::Upload(params) => {
            let config: Config = load_config(&params)
                .context("load mapping config")?;
            let configured_model = config.model;
            let (buttons, knobs) = (config.rows * config.columns, config.knobs);
            let layers = config.render().context("render mapping config")?;

            let (device, model) = open_device(&options.devel_options, configured_model)?;
            if configured_model.is_none() {
                eprintln!(
                    "⚠️ Configuration file does not specify `model`. This field will be required in a future version. Add `model: {model}`."
                );
            }
            let keyboard = create_driver(model, buttons, knobs)?;

            let mut output = Vec::new();

            // Apply keyboard mapping.
            for (layer_idx, layer) in layers.iter().enumerate() {
                for (button_idx, macro_) in layer.buttons.iter().enumerate() {
                    if let Some(macro_) = macro_ {
                        keyboard.bind_key(layer_idx as u8, Key::Button(button_idx as u8), macro_, &mut output)
                            .context("bind key")?;
                    }
                }

                for (knob_idx, knob) in layer.knobs.iter().enumerate() {
                    if let Some(macro_) = &knob.ccw {
                        keyboard.bind_key(layer_idx as u8, Key::Knob(knob_idx as u8, KnobAction::RotateCCW), macro_, &mut output)?;
                    }
                    if let Some(macro_) = &knob.press {
                        keyboard.bind_key(layer_idx as u8, Key::Knob(knob_idx as u8, KnobAction::Press), macro_, &mut output)?;
                    }
                    if let Some(macro_) = &knob.cw {
                        keyboard.bind_key(layer_idx as u8, Key::Knob(knob_idx as u8, KnobAction::RotateCW), macro_, &mut output)?;
                    }
                }
            }

            // Send all accumulated data to device
            send_to_device(&device, &output)?;
        }

        Command::Led(LedCommand { model, mut args }) => {
            let (device, model) = open_device(&options.devel_options, model)?;
            // TODO: fix this dirty hack
            let mut keyboard = create_driver(model, 0, 0)?;
            let mut output = Vec::new();

            args.insert(0, "led".to_string());
            keyboard.set_led(&args, &mut output)?;
            send_to_device(&device, &output)?;
        }

        Command::Capture(params) => {
            let target = match (options.devel_options.vendor_id, options.devel_options.product_id) {
                (Some(vid), Some(pid)) => vec![(vid, pid)],
                (vid, pid) => KeyboardModel::all_supported_vid_pid().into_iter()
                    .filter(|(v, p)| vid.is_none_or(|vid| vid == *v) && pid.is_none_or(|pid| pid == *p))
                    .collect(),
            };
            let config = capture::capture(&params, target)?;
            match &params.output {
                Some(path) => {
                    std::fs::write(path, &config).context("write config file")?;
                    eprintln!("config is written to {}", path.to_string_lossy());
                }
                None => print!("{config}"),
            }
        }

        Command::TestLed(TestLedCommand { model, mut args }) => {
            // Create driver without USB device initialization
            let mut keyboard = create_driver(model, 0, 0)?;
            let mut output = Vec::new();

            // Validate LED arguments
            args.insert(0, "test-led".to_string());
            keyboard.set_led(&args, &mut output)?;

            println!("Generated {} bytes of data", output.len());
        }
    }

    Ok(())
}

fn send_to_device(device: &HidDevice, output: &[u8]) -> Result<()> {
    // Process output buffer in 64-byte chunks
    for chunk in output.chunks(64) {
        debug!("send: {:02x?}", chunk);
        // Each message starts with report ID (0x03) followed by 63 bytes of data,
        // while HID output report has 64 data bytes, so pad it.
        let mut report = [0u8; 65];
        report[..chunk.len()].copy_from_slice(chunk);
        let written = device.write(&report).context("write to HID device")?;
        ensure!(written == report.len(), "not all data written");
    }
    Ok(())
}

fn open_device(
    devel_options: &DevelOptions,
    configured_model: Option<KeyboardModel>,
) -> Result<(HidDevice, KeyboardModel)> {
    let api = HidApi::new().context("initialize HID API")?;

    // Find HID device based on the configured model or product id
    let (info, model) = find_device(&api, devel_options, configured_model).context("find HID device")?;
    let device = info.open_device(&api).context("open HID device")?;

    // Initialize device. Vendor tool sends empty report with ID 0x03 the same way.
    let mut init = [0u8; 64];
    init[0] = 0x03;
    send_to_device(&device, &init)?;

    Ok((device, model))
}

fn create_driver(model: KeyboardModel, buttons: u8, knobs: u8) -> Result<Box<dyn Keyboard>> {
    let keyboard: Box<dyn Keyboard> = match model {
        KeyboardModel::Ch57x_1 => {
            Box::new(k884x::Keyboard884x::new(buttons, knobs)?)
        }
        KeyboardModel::Ch57x_2 => {
            Box::new(k8890::Keyboard8890::new())
        }
        KeyboardModel::Ch57x_3 => {
            Box::new(k8850_4x4::Keyboard8850_4x4::new())
        }
    };
    Ok(keyboard)
}

fn find_device<'a>(
    api: &'a HidApi,
    devel_options: &DevelOptions,
    configured_model: Option<KeyboardModel>,
) -> Result<(&'a DeviceInfo, KeyboardModel)> {
    let mut found = vec![];
    for info in api.device_list() {
        let path = info.path().to_string_lossy();
        debug!(
            "ID {:04x}:{:04x} interface {} usage {:04x}:{:04x} path {}",
            info.vendor_id(),
            info.product_id(),
            info.interface_number(),
            info.usage_page(),
            info.usage(),
            path
        );

        if let Some(wanted) = &devel_options.path && path != wanted.as_str() {
            continue;
        }

        // Keyboard exposes several HID interfaces (keyboard, mouse, media keys),
        // configuration is accepted by vendor-defined one only.
        match devel_options.interface_number {
            Some(num) if info.interface_number() != num => continue,
            None if info.usage_page() < 0xff00 => continue,
            _ => {}
        }

        if let Some(vid) = devel_options.vendor_id {
            if info.vendor_id() != vid {
                continue;
            }
        }

        if let Some(pid) = devel_options.product_id {
            if info.product_id() != pid {
                continue;
            }
        }

        let models = if let Some(model) = configured_model {
            let supported_pairs = model.supported_vid_pid();
            let device_vid = info.vendor_id();
            let device_pid = info.product_id();

            let supported = match (devel_options.vendor_id, devel_options.product_id) {
                (Some(_), Some(_)) => {
                    true
                },
                (Some(_), None) => {
                    // Vendor ID is specified by user, accept it, but check that Product ID is among
                    // supported by this model.
                    supported_pairs.iter().any(|(_, pid)| *pid == device_pid)
                },
                (None, Some(_)) => {
                    // Product ID is specified by user, accept it, but check that Vendor ID is among
                    // supported by this model.
                    supported_pairs.iter().any(|(vid, _)| *vid == device_vid)
                }
                (None, None) => {
                    supported_pairs.contains(&(device_vid, device_pid))
                }
            };

            if !supported {
                continue;
            }

            vec![model]
        } else {
            let models = KeyboardModel::from_vid_pid(info.vendor_id(), info.product_id());
            if models.is_empty() {
                continue;
            }
            models
        };

        found.push((info, models));
    }

    match found.len() {
        0 => Err(anyhow!(
            "CH57x keyboard device not found. Use --vendor-id and/or --product-id to override."
        )),
        1 => {
            let (info, models) = found.pop().unwrap();
            if models.len() == 1 {
                return Ok((info, models[0]));
            }

            Err(anyhow!(indoc! {"
                Found device, but there are several different models which can use such product ID.
                You need to select model and:
                * write it to configuration file ('model' field) for 'upload' command
                * or provide `--model` argument for 'led' command
                Possible values inferred from product ID: {}
                If you are not sure which model to use, just try each and find one which works.
            "}, models.iter().map(|model| format!("{model}")).join("\n")))
        }
        _ => {
            Err(anyhow!(indoc! {"
                Several compatible devices are found.
                Unfortunately, this model of keyboard doesn't have serial number.
                So specify HID device path using --path option.

                Paths:
                {}
            "}, found.iter()
                     .map(|(info, _)| info.path().to_string_lossy())
                     .join("\n")))
        }
    }
}

fn load_config(params: &ConfigParams) -> Result<Config> {
    // Load and validate mapping.
    let mut stdin_reader: BufReader<StdinLock<'static>>;
    let mut file_reader: BufReader<std::fs::File>;
    let reader: &mut dyn Read = match &params.config_path {
        Some(path) => {
            let file = std::fs::File::open(path).context("open config file")?;
            file_reader = BufReader::new(file);
            &mut file_reader
        }
        None => {
            stdin_reader = BufReader::new(std::io::stdin().lock());
            &mut stdin_reader
        }
    };
    Ok(serde_yaml::from_reader(reader)?)
}
