//! The `[mac-clean]` section of the config file.

use std::path::PathBuf;

use serde::Deserialize;

use crate::model::ItemKind;

/// The `[mac-clean]` section of the config file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MacCleanConfig {
    /// Kinds that are not searched unless `--kind` asks for them.
    #[serde(default)]
    pub disable: Vec<String>,
    /// Entry names that are never offered (see [`crate::is_ignored`]).
    #[serde(default)]
    pub ignore: Vec<String>,
    /// More directories to search for installed apps.
    #[serde(default)]
    pub app_dirs: Vec<PathBuf>,
}

/// What is wrong with the `[mac-clean]` section.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// `disable` names a kind that does not exist.
    #[error("unknown kind \"{name}\" in mac-clean.disable; valid kinds: {valid}")]
    UnknownKind {
        /// The unknown name.
        name: String,
        /// The names that exist, joined by commas.
        valid: String,
    },
    /// An `ignore` entry is empty or contains a slash.
    #[error("invalid entry \"{0}\" in mac-clean.ignore: expected a file name without \"/\"")]
    InvalidIgnore(String),
    /// An `app_dirs` entry is not absolute.
    #[error("mac-clean.app_dirs entry \"{}\" is not an absolute path", .0.display())]
    RelativeAppDir(PathBuf),
}

impl MacCleanConfig {
    /// The kinds that are searched when `--kind` is not given: all of them,
    /// in the order of [`ItemKind::ALL`], without those in `disable`. Also
    /// checks `ignore` and `app_dirs`, so call it before anything is scanned.
    ///
    /// # Errors
    ///
    /// Fails on the first mistake in the section.
    pub fn enabled_kinds(&self) -> Result<Vec<ItemKind>, ConfigError> {
        let mut disabled = Vec::new();
        for name in &self.disable {
            let kind = ItemKind::from_name(name).ok_or_else(|| ConfigError::UnknownKind {
                name: name.clone(),
                valid: ItemKind::names(),
            })?;
            disabled.push(kind);
        }
        for name in &self.ignore {
            if name.is_empty() || name.contains('/') {
                return Err(ConfigError::InvalidIgnore(name.clone()));
            }
        }
        for dir in &self.app_dirs {
            if !dir.is_absolute() {
                return Err(ConfigError::RelativeAppDir(dir.clone()));
            }
        }
        Ok(ItemKind::ALL
            .into_iter()
            .filter(|kind| !disabled.contains(kind))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_enables_every_kind() {
        let config = MacCleanConfig::default();
        assert_eq!(config.enabled_kinds().unwrap(), ItemKind::ALL);
    }

    #[test]
    fn parses_from_toml() {
        let text = "disable = [\"installer\", \"log\"]\n\
                    ignore = [\"com.example.tool\", \"Homebrew\"]\n\
                    app_dirs = [\"/Volumes/Data/Applications\"]\n";
        let config: MacCleanConfig = toml::from_str(text).unwrap();
        assert_eq!(
            config.enabled_kinds().unwrap(),
            [ItemKind::Leftover, ItemKind::Cache, ItemKind::Xcode]
        );
        assert_eq!(config.ignore, ["com.example.tool", "Homebrew"]);
        assert_eq!(
            config.app_dirs,
            [PathBuf::from("/Volumes/Data/Applications")]
        );

        let with_unknown = format!("colour = true\n{text}");
        assert!(toml::from_str::<MacCleanConfig>(&with_unknown).is_err());
    }

    #[test]
    fn unknown_kind_is_an_error() {
        let config = MacCleanConfig {
            disable: vec!["caches".into()],
            ..Default::default()
        };
        let err = config.enabled_kinds().unwrap_err();
        assert_eq!(
            err.to_string(),
            "unknown kind \"caches\" in mac-clean.disable; \
             valid kinds: leftover, cache, log, xcode, installer"
        );
    }

    #[test]
    fn invalid_ignore_entries_are_errors() {
        for bad in ["", "Library/Caches/pip", "/abs"] {
            let config = MacCleanConfig {
                ignore: vec![bad.into()],
                ..Default::default()
            };
            assert_eq!(
                config.enabled_kinds(),
                Err(ConfigError::InvalidIgnore(bad.into())),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn relative_app_dir_is_an_error() {
        let config = MacCleanConfig {
            app_dirs: vec![PathBuf::from("Applications")],
            ..Default::default()
        };
        assert_eq!(
            config.enabled_kinds(),
            Err(ConfigError::RelativeAppDir(PathBuf::from("Applications")))
        );
    }
}
