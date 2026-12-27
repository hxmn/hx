use std::path::{Path, PathBuf};

/// Searched for installed apps on macOS, together with `~/Applications` and
/// the config's `app_dirs`, when `--apps` is not given.
pub const SYSTEM_APP_DIR: &str = "/Applications";

/// What the directories are worked out from.
pub struct DirInputs<'a> {
    pub is_macos: bool,
    /// `--home`
    pub home: Option<&'a Path>,
    /// `--apps`
    pub app_dirs: &'a [PathBuf],
    /// `$HOME`
    pub env_home: Option<PathBuf>,
    /// `app_dirs` from the config file.
    pub config_app_dirs: &'a [PathBuf],
}

#[derive(Debug, PartialEq, Eq)]
pub struct MacCleanDirs {
    /// The home directory to scan, as given.
    pub home: PathBuf,
    /// Where installed apps are looked for.
    pub app_dirs: Vec<PathBuf>,
}

/// `Err` is a usage error message.
pub fn resolve_dirs(inputs: DirInputs) -> Result<MacCleanDirs, &'static str> {
    let home = match (inputs.home, inputs.is_macos) {
        (Some(home), _) => home.to_path_buf(),
        (None, true) => inputs
            .env_home
            .filter(|home| !home.as_os_str().is_empty())
            .ok_or("HOME is not set: pass --home <DIR> and --apps <DIR>")?,
        (None, false) => {
            return Err(
                "hx mac-clean scans a macOS home directory: on this system pass --home <DIR> and --apps <DIR>",
            );
        }
    };
    let apps = if inputs.app_dirs.is_empty() {
        let mut apps = vec![PathBuf::from(SYSTEM_APP_DIR), home.join("Applications")];
        apps.extend(inputs.config_app_dirs.iter().cloned());
        apps
    } else {
        inputs.app_dirs.to_vec()
    };
    Ok(MacCleanDirs {
        home,
        app_dirs: apps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(items: &[&str]) -> Vec<PathBuf> {
        items.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn macos_defaults_come_from_the_environment() {
        let extra = paths(&["/Volumes/Data/Applications"]);
        let dirs = resolve_dirs(DirInputs {
            is_macos: true,
            home: None,
            app_dirs: &[],
            env_home: Some(PathBuf::from("/Users/u")),
            config_app_dirs: &extra,
        })
        .unwrap();
        assert_eq!(dirs.home, PathBuf::from("/Users/u"));
        assert_eq!(
            dirs.app_dirs,
            paths(&[
                "/Applications",
                "/Users/u/Applications",
                "/Volumes/Data/Applications"
            ])
        );
    }

    #[test]
    fn apps_flag_replaces_every_other_app_directory() {
        let given = paths(&["/a", "/b"]);
        let extra = paths(&["/Volumes/Data/Applications"]);
        for is_macos in [true, false] {
            let dirs = resolve_dirs(DirInputs {
                is_macos,
                home: Some(Path::new("/mnt/mac/Users/u")),
                app_dirs: &given,
                env_home: Some(PathBuf::from("/home/me")),
                config_app_dirs: &extra,
            })
            .unwrap();
            assert_eq!(dirs.home, PathBuf::from("/mnt/mac/Users/u"));
            assert_eq!(dirs.app_dirs, given);
        }
    }

    #[test]
    fn other_systems_need_the_home_flag() {
        let given = paths(&["/a"]);
        for apps in [&[][..], &given[..]] {
            let err = resolve_dirs(DirInputs {
                is_macos: false,
                home: None,
                app_dirs: apps,
                env_home: Some(PathBuf::from("/home/me")),
                config_app_dirs: &[],
            })
            .unwrap_err();
            assert!(err.contains("pass --home <DIR> and --apps <DIR>"), "{err}");
        }
    }

    #[test]
    fn macos_without_home_variable_is_an_error() {
        for env_home in [None, Some(PathBuf::new())] {
            let err = resolve_dirs(DirInputs {
                is_macos: true,
                home: None,
                app_dirs: &[],
                env_home,
                config_app_dirs: &[],
            })
            .unwrap_err();
            assert!(err.starts_with("HOME is not set"), "{err}");
        }
    }
}
