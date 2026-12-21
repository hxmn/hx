//! The root config: one section per command, each owned by its crate.

use std::path::Path;

/// The whole config file.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub clean: hx_clean::CleanConfig,
    #[serde(default, rename = "mac-clean")]
    pub mac_clean: hx_mac_clean::MacCleanConfig,
    #[serde(default)]
    pub shuttle: hx_shuttle::ShuttleConfig,
}

/// Loads the config from `explicit`, or from the default location.
pub fn load(explicit: Option<&Path>) -> Result<Config, hx_core::config::ConfigError> {
    hx_core::config::load(explicit)
}
