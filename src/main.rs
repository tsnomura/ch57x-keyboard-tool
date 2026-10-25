use std::io::BufReader;

use ch57x_keyboard_tool::config::Config;
use ch57x_keyboard_tool::keyboard::{MediaCode, Modifier, WellKnownCode};
use ch57x_keyboard_tool::options::{Command, ConfigParams, LedCommand, Options, TestLedCommand};
use ch57x_keyboard_tool::{capture, device};

use anyhow::Result;
use itertools::Itertools;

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
            let model = device::upload(config, &options.devel_options)?;
            if configured_model.is_none() {
                eprintln!(
                    "⚠️ Configuration file does not specify `model`. This field will be required in a future version. Add `model: {model}`."
                );
            }
        }

        Command::Led(LedCommand { model, args }) => {
            device::set_led(model, args, &options.devel_options)?;
        }

        Command::Capture(params) => {
            let target = device::target_vid_pid(&options.devel_options);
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
            let mut keyboard = device::create_driver(model, 0, 0)?;
            let mut output = Vec::new();

            // Validate LED arguments
            args.insert(0, "test-led".to_string());
            keyboard.set_led(&args, &mut output)?;

            println!("Generated {} bytes of data", output.len());
        }
    }

    Ok(())
}

fn load_config(params: &ConfigParams) -> Result<Config> {
    // Load and validate mapping.
    match &params.config_path {
        Some(path) => {
            let file = std::fs::File::open(path).context("open config file")?;
            ch57x_keyboard_tool::load_config(BufReader::new(file))
        }
        None => ch57x_keyboard_tool::load_config(BufReader::new(std::io::stdin().lock())),
    }
}
