//! Permanent removal of a confirmed item (ADR-0007).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::locations::{LEFTOVER_LOCATIONS, STALE_LOCATIONS, is_protected};

// Each message is complete in itself: no variant reports a source, so the
// text is the same whether an error is printed alone or as part of a chain.
#[derive(Debug, thiserror::Error)]
pub enum DeleteError {
    #[error("{} is not an entry of a scanned directory below {}", path.display(), home.display())]
    OutsideLocations { path: PathBuf, home: PathBuf },
    #[error("{} has a protected or hidden name", .0.display())]
    Protected(PathBuf),
    #[error("{} is a symbolic link", .0.display())]
    Symlink(PathBuf),
    #[error("{0}")]
    Io(io::Error),
}

/// Deletes `path` for good: a file, or a directory with everything in it.
///
/// The scan only offers entries of the known locations, but this function
/// does not rely on that. It checks again that `path` lies directly inside
/// one of the locations below `home`, that its name is neither protected nor
/// hidden, and that it is not a symlink. `home` must be the path the items
/// were found under.
pub fn delete(home: &Path, path: &Path) -> Result<(), DeleteError> {
    let name = location_entry_name(home, path).ok_or_else(|| DeleteError::OutsideLocations {
        path: path.to_path_buf(),
        home: home.to_path_buf(),
    })?;
    if name.starts_with('.') || is_protected(&name) {
        return Err(DeleteError::Protected(path.to_path_buf()));
    }
    let meta = fs::symlink_metadata(path).map_err(DeleteError::Io)?;
    if meta.file_type().is_symlink() {
        return Err(DeleteError::Symlink(path.to_path_buf()));
    }
    if meta.is_dir() {
        // Symlinks inside the directory are removed, not followed.
        fs::remove_dir_all(path).map_err(DeleteError::Io)
    } else {
        fs::remove_file(path).map_err(DeleteError::Io)
    }
}

/// The file name of `path`, when `path` is `<home>/<location>/<name>` for one
/// of the locations. Paths are compared component by component, so a path
/// with `..` in it never qualifies.
fn location_entry_name(home: &Path, path: &Path) -> Option<String> {
    let parent = path.parent()?;
    let name = path.file_name()?;
    let leftover = LEFTOVER_LOCATIONS.iter().map(|location| location.dir);
    let stale = STALE_LOCATIONS.iter().map(|location| location.dir);
    leftover
        .chain(stale)
        .any(|dir| parent == home.join(dir))
        .then(|| name.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn home() -> TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let lib = tmp.path().join("Library");
        fs::create_dir_all(lib.join("Caches/com.gone.editor/sub")).unwrap();
        fs::write(lib.join("Caches/com.gone.editor/sub/blob"), b"data").unwrap();
        fs::create_dir_all(lib.join("Caches/Homebrew")).unwrap();
        fs::create_dir_all(lib.join("Preferences")).unwrap();
        fs::write(lib.join("Preferences/com.gone.editor.plist"), b"prefs").unwrap();
        fs::write(lib.join("Preferences/com.apple.finder.plist"), b"prefs").unwrap();
        fs::create_dir_all(lib.join("Application Support/com.gone.editor/deep")).unwrap();
        fs::create_dir_all(lib.join("Mail/V10")).unwrap();
        fs::create_dir_all(tmp.path().join("Downloads")).unwrap();
        fs::write(tmp.path().join("Downloads/Editor.dmg"), b"image").unwrap();
        fs::create_dir_all(tmp.path().join("Documents/work")).unwrap();
        tmp
    }

    #[test]
    fn deletes_a_directory_and_keeps_its_siblings() {
        let tmp = home();
        let caches = tmp.path().join("Library/Caches");
        delete(tmp.path(), &caches.join("com.gone.editor")).unwrap();
        assert!(!caches.join("com.gone.editor").exists());
        assert!(caches.join("Homebrew").is_dir());
        assert!(caches.is_dir());
    }

    #[test]
    fn deletes_a_file() {
        let tmp = home();
        let prefs = tmp.path().join("Library/Preferences");
        delete(tmp.path(), &prefs.join("com.gone.editor.plist")).unwrap();
        assert!(!prefs.join("com.gone.editor.plist").exists());
        assert!(prefs.join("com.apple.finder.plist").exists());

        let downloads = tmp.path().join("Downloads");
        delete(tmp.path(), &downloads.join("Editor.dmg")).unwrap();
        assert!(!downloads.join("Editor.dmg").exists());
        assert!(downloads.is_dir());
    }

    #[test]
    fn refuses_everything_that_is_not_an_entry_of_a_location() {
        let tmp = home();
        let h = tmp.path();
        let other = tempfile::tempdir().unwrap();
        fs::create_dir_all(other.path().join("Library/Caches/x")).unwrap();
        for path in [
            // The home directory, a location itself, and their parents.
            h.to_path_buf(),
            h.join("Library"),
            h.join("Library/Caches"),
            h.join("Downloads"),
            // Not a location.
            h.join("Documents/work"),
            h.join("Library/Mail/V10"),
            // Deeper than an entry.
            h.join("Library/Application Support/com.gone.editor/deep"),
            // Looks like an entry, but reaches it through `..`.
            h.join("Library/Caches/../Caches/Homebrew"),
            h.join("Library/Caches/Homebrew/.."),
            // An entry of a location below another home directory.
            other.path().join("Library/Caches/x"),
        ] {
            let err = delete(h, &path).unwrap_err();
            assert!(
                matches!(err, DeleteError::OutsideLocations { .. }),
                "{}: {err:?}",
                path.display()
            );
        }
        for kept in [
            "Library/Caches/Homebrew",
            "Library/Caches/com.gone.editor/sub/blob",
            "Library/Application Support/com.gone.editor/deep",
            "Library/Mail/V10",
            "Documents/work",
        ] {
            assert!(h.join(kept).exists(), "{kept} is gone");
        }
        assert!(other.path().join("Library/Caches/x").exists());
    }

    #[test]
    fn refuses_protected_and_hidden_names() {
        let tmp = home();
        let lib = tmp.path().join("Library");
        fs::create_dir_all(lib.join("Caches/.hidden")).unwrap();
        for path in [
            lib.join("Preferences/com.apple.finder.plist"),
            lib.join("Caches/.hidden"),
        ] {
            let err = delete(tmp.path(), &path).unwrap_err();
            assert!(matches!(err, DeleteError::Protected(_)), "{err:?}");
            assert!(path.exists());
        }
    }

    #[test]
    fn missing_path_is_an_error() {
        let tmp = home();
        let err = delete(tmp.path(), &tmp.path().join("Library/Logs/gone")).unwrap_err();
        assert!(matches!(err, DeleteError::Io(_)), "{err:?}");
        // The reason is part of the message, once.
        let message = err.to_string();
        assert_eq!(message.matches("(os error").count(), 1, "{message}");
        assert!(std::error::Error::source(&err).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_is_refused_and_its_target_stays() {
        use std::os::unix::fs::symlink;
        let tmp = home();
        let link = tmp.path().join("Library/Caches/link");
        symlink(tmp.path().join("Documents"), &link).unwrap();
        let err = delete(tmp.path(), &link).unwrap_err();
        assert!(matches!(err, DeleteError::Symlink(_)), "{err:?}");
        assert!(link.symlink_metadata().is_ok());
        assert!(tmp.path().join("Documents/work").is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_inside_a_directory_are_not_followed() {
        use std::os::unix::fs::symlink;
        let tmp = home();
        let item = tmp.path().join("Library/Caches/com.gone.editor");
        symlink(tmp.path().join("Documents"), item.join("docs")).unwrap();
        delete(tmp.path(), &item).unwrap();
        assert!(!item.exists());
        assert!(tmp.path().join("Documents/work").is_dir());
    }
}
