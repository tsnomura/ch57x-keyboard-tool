pub mod capture;
pub mod config;
pub mod device;
pub mod keyboard;
pub mod options;
pub mod parse;

use std::io::Read;

use anyhow::Result;

use crate::config::Config;

/// Loads key mappings config from YAML.
pub fn load_config(reader: impl Read) -> Result<Config> {
    Ok(serde_yaml::from_reader(reader)?)
}
