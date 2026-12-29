//! Where hx keeps files of its own.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The hx cache directory: `$XDG_CACHE_HOME/hx` when that variable holds an
/// absolute path, else `$HOME/.cache/hx`. `None` when neither is usable.
pub fn cache_dir(xdg_cache_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    let base = match xdg_cache_home.map(Path::new) {
        Some(xdg) if xdg.is_absolute() => xdg.to_path_buf(),
        _ => {
            let home = home.filter(|h| !h.is_empty())?;
            Path::new(home).join(".cache")
        }
    };
    Some(base.join("hx"))
}

#[cfg(test)]
mod tests;
