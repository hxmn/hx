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
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, Default, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Section {
        #[serde(default)]
        name: String,
    }

    #[test]
    fn default_path_prefers_absolute_xdg() {
        assert_eq!(
            default_path(Some(OsStr::new("/x")), Some(OsStr::new("/h"))),
            Some(PathBuf::from("/x/hx/config.toml"))
        );
    }

    #[test]
    fn default_path_ignores_empty_or_relative_xdg() {
        for xdg in ["", "rel"] {
            assert_eq!(
                default_path(Some(OsStr::new(xdg)), Some(OsStr::new("/h"))),
                Some(PathBuf::from("/h/.config/hx/config.toml")),
                "xdg = {xdg:?}"
            );
        }
    }

    #[test]
    fn default_path_without_home_is_none() {
        assert_eq!(default_path(None, None), None);
        assert_eq!(default_path(None, Some(OsStr::new(""))), None);
    }

    fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn load_reads_explicit_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = write(tmp.path(), "c.toml", "name = \"a\"\n");
        let config: Section = load(Some(&path)).unwrap();
        assert_eq!(config.name, "a");
    }

    #[test]
    fn load_explicit_missing_file_is_error() {
        let tmp = tempfile::tempdir().unwrap();
        let err = load::<Section>(Some(&tmp.path().join("none.toml"))).unwrap_err();
        assert!(matches!(err, ConfigError::Read { .. }), "{err:?}");
    }

    #[test]
    fn load_rejects_invalid_toml() {
        let tmp = tempfile::tempdir().unwrap();
        let path = write(tmp.path(), "c.toml", "name = \n");
        let err = load::<Section>(Some(&path)).unwrap_err();
        assert!(matches!(err, ConfigError::Parse { .. }), "{err:?}");
    }

    #[test]
    fn load_rejects_unknown_key() {
        let tmp = tempfile::tempdir().unwrap();
        let path = write(tmp.path(), "c.toml", "nope = 1\n");
        let err = load::<Section>(Some(&path)).unwrap_err();
        assert!(matches!(err, ConfigError::Parse { .. }), "{err:?}");
    }
}
