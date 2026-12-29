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
mod tests;
