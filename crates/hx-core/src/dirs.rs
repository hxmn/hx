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
mod tests {
    use super::*;

    fn os_text(text: &str) -> Option<&OsStr> {
        Some(OsStr::new(text))
    }

    #[test]
    fn xdg_cache_home_wins_when_absolute() {
        assert_eq!(
            cache_dir(os_text("/x/cache"), os_text("/home/u")),
            Some(PathBuf::from("/x/cache/hx"))
        );
    }

    #[test]
    fn falls_back_to_home() {
        for xdg in [None, os_text(""), os_text("relative/cache")] {
            assert_eq!(
                cache_dir(xdg, os_text("/home/u")),
                Some(PathBuf::from("/home/u/.cache/hx"))
            );
        }
    }

    #[test]
    fn there_is_no_cache_dir_without_home() {
        assert_eq!(cache_dir(None, None), None);
        assert_eq!(cache_dir(os_text("rel"), os_text("")), None);
    }
}
