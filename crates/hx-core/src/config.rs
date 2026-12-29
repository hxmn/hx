//! Locating and loading the hx config file.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

use serde::de::DeserializeOwned;

/// Why the config file could not be used.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The file is missing or cannot be read.
    #[error("cannot read config file {}", path.display())]
    Read {
        /// The config file.
        path: PathBuf,
        /// What the system reported.
        source: io::Error,
    },
    /// The file is not valid TOML, or has unknown or wrong settings.
    #[error("invalid config file {}", path.display())]
    Parse {
        /// The config file.
        path: PathBuf,
        /// Where and what the mistake is.
        source: toml::de::Error,
    },
}

/// The default config location: `$XDG_CONFIG_HOME/hx/config.toml` when that
/// variable holds an absolute path, else `$HOME/.config/hx/config.toml`.
pub fn default_path(xdg_config_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    let base = match xdg_config_home.map(Path::new) {
        Some(xdg) if xdg.is_absolute() => xdg.to_path_buf(),
        _ => {
            let home = home.filter(|h| !h.is_empty())?;
            Path::new(home).join(".config")
        }
    };
    Some(base.join("hx").join("config.toml"))
}

/// Loads the config. An explicitly named file must exist; a missing default
/// file yields `T::default()`.
///
/// # Errors
///
/// Fails when an explicitly named file is missing, and when a file cannot be
/// read or is not a valid `T`.
pub fn load<T: DeserializeOwned + Default>(explicit: Option<&Path>) -> Result<T, ConfigError> {
    let default = || {
        let xdg = env::var_os("XDG_CONFIG_HOME");
        let home = env::var_os("HOME");
        default_path(xdg.as_deref(), home.as_deref())
    };
    let Some(path) = explicit.map(Path::to_path_buf).or_else(default) else {
        return Ok(T::default());
    };
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if explicit.is_none() && err.kind() == io::ErrorKind::NotFound => {
            return Ok(T::default());
        }
        Err(source) => return Err(ConfigError::Read { path, source }),
    };
    toml::from_str(&text).map_err(|source| ConfigError::Parse { path, source })
}

#[cfg(test)]
mod tests;
