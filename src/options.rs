use std::ffi::OsString;
use std::num::ParseIntError;

use clap::{Args, Parser, Subcommand};
use crate::config::KeyboardModel;

#[derive(Parser)]
pub struct Options {
    #[command(subcommand)]
    pub command: Command,

    #[clap(flatten)]
    pub devel_options: DevelOptions,
}

#[derive(Args, Default)]
#[clap(version, next_help_heading = "Internal options (use with caution)")]
pub struct DevelOptions {
    #[arg(long, value_parser=hex_or_decimal)]
    pub vendor_id: Option<u16>,

    #[arg(long, value_parser=hex_or_decimal)]
    pub product_id: Option<u16>,

    /// HID device path (use when several compatible devices are connected)
    #[arg(long)]
    pub path: Option<String>,

    #[arg(long)]
    pub interface_number: Option<i32>,
}

pub fn hex_or_decimal(s: &str) -> Result<u16, ParseIntError>
{
    if s.to_ascii_lowercase().starts_with("0x") {
        u16::from_str_radix(&s[2..], 16)
    } else {
        #[allow(clippy::from_str_radix_10)] // For consistency with code above
        u16::from_str_radix(s, 10)
    }
}

#[derive(Subcommand)]
pub enum Command {
    /// Show supported keys and modifiers
    ShowKeys,

    /// Validate key mappings config on stdin
    Validate(ConfigParams),

    /// Upload key mappings from stdin to device
    Upload(ConfigParams),

    /// Select LED backlight mode
    Led(LedCommand),

    /// Record what keyboard emits on each button/knob and print it as config
    Capture(CaptureParams),

    /// Test LED mode specification without device initialization (hidden command)
    #[command(hide = true)]
    TestLed(TestLedCommand),
}

#[derive(Parser)]
pub struct ConfigParams {
    /// Path to config file to upload.
    /// If not given, read from stdin.
    pub config_path: Option<OsString>,
}

#[derive(Parser)]
pub struct CaptureParams {
    /// Number of button rows (in normal orientation)
    #[arg(long)]
    pub rows: u8,

    /// Number of button columns (in normal orientation)
    #[arg(long)]
    pub columns: u8,

    /// Number of knobs
    #[arg(long)]
    pub knobs: u8,

    /// Number of layers to capture
    #[arg(long, default_value_t = 1)]
    pub layers: u8,

    /// Time without events after which action is considered complete, in milliseconds
    #[arg(long, default_value_t = 500)]
    pub quiet_ms: u64,

    /// Path to write config to. If not given, write to stdout.
    #[arg(long, short)]
    pub output: Option<OsString>,
}

#[derive(Parser)]
pub struct LedCommand {
    #[arg(long)]
    pub model: Option<KeyboardModel>,

    #[arg(num_args=0.., allow_hyphen_values=true)]
    pub args: Vec<String>,
}

#[derive(Parser)]
pub struct TestLedCommand {
    #[arg(long)]
    pub model: KeyboardModel,

    /// LED command arguments (layer and mode)
    #[arg(num_args=0.., allow_hyphen_values=true)]
    pub args: Vec<String>,
}
