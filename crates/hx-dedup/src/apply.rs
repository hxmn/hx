//! Deleting a duplicate, or replacing it with a link to its original
//! (ADR-0008).

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::hash::has_same_content;
use crate::model::{Match, Mode, device_and_inode};

/// Why a duplicate was left as it was.
#[derive(Debug, thiserror::Error)]
pub enum ApplyError {
    /// The path is not inside the duplicates directory.
    #[error("not below the duplicates directory")]
    OutsideRoot,
    /// The duplicate was replaced by something else since the scan.
    #[error("no longer a regular file")]
    NotAFile,
    /// The original was replaced by something else since the scan.
    #[error("the original {} is no longer a regular file", .0.display())]
    OriginalNotAFile(PathBuf),
    /// Both paths lead to one file, so there is no copy to remove.
    #[error("already the same file as the original")]
    SameFile,
    /// One of the files was changed since the scan.
    #[error("content differs from the original {}", .0.display())]
    Changed(PathBuf),
    /// The original is gone or cannot be examined.
    #[error("cannot read the original {}", path.display())]
    Original {
        /// The original.
        path: PathBuf,
        /// What the system reported.
        source: io::Error,
    },
    /// The link could not be created.
    #[error("cannot create the link")]
    Link(#[source] io::Error),
    /// The files could not be read, or the duplicate could not be changed.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Checks `found` again and then deletes or replaces the duplicate. Nothing
/// is changed when a check fails. `root` is the canonical duplicates
/// directory.
///
/// # Errors
///
/// Fails when the files no longer match what the scan found, and when they
/// cannot be read, removed or linked.
pub fn apply(mode: Mode, root: &Path, found: &Match) -> Result<(), ApplyError> {
    let (duplicate, original) = (&found.duplicate, &found.original);
    if duplicate == root || !duplicate.starts_with(root) {
        return Err(ApplyError::OutsideRoot);
    }
    let duplicate_meta = fs::symlink_metadata(duplicate)?;
    if !duplicate_meta.is_file() {
        return Err(ApplyError::NotAFile);
    }
    let original_meta = fs::symlink_metadata(original).map_err(|source| ApplyError::Original {
        path: original.clone(),
        source,
    })?;
    if !original_meta.is_file() {
        return Err(ApplyError::OriginalNotAFile(original.clone()));
    }
    let (duplicate_id, original_id) = (
        device_and_inode(&duplicate_meta),
        device_and_inode(&original_meta),
    );
    if duplicate_id.1 != 0 && duplicate_id == original_id {
        return Err(ApplyError::SameFile);
    }
    if !has_same_content(duplicate, original)? {
        return Err(ApplyError::Changed(original.clone()));
    }
    match mode {
        Mode::Delete => fs::remove_file(duplicate).map_err(ApplyError::Io),
        Mode::Symlink => replace(duplicate, |tmp| symlink(original, tmp)),
        Mode::Hardlink => replace(duplicate, |tmp| fs::hard_link(original, tmp)),
    }
}

// The path of the duplicate never goes missing: docs/adrs/ADR-0008-dedup-matching-cache-and-replacement.md
fn replace(path: &Path, create: impl FnOnce(&Path) -> io::Result<()>) -> Result<(), ApplyError> {
    let tmp = temporary_path(path).ok_or(ApplyError::NotAFile)?;
    create(&tmp).map_err(ApplyError::Link)?;
    fs::rename(&tmp, path).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        ApplyError::Io(err)
    })
}

/// `dir/.name.hx-dedup-tmp` for `dir/name`.
#[must_use]
pub fn temporary_path(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?;
    let mut tmp = std::ffi::OsString::from(".");
    tmp.push(name);
    tmp.push(".hx-dedup-tmp");
    Some(path.with_file_name(tmp))
}

#[cfg(unix)]
fn symlink(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(not(unix))]
fn symlink(_target: &Path, _link: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "symlinks are not supported on this system",
    ))
}

/// Removes the directories below `root` that deleting `deleted` left empty,
/// but not `root` itself. Returns how many were removed.
#[must_use]
pub fn remove_emptied_dirs(root: &Path, deleted: &[PathBuf]) -> usize {
    let mut dirs: BTreeSet<&Path> = deleted.iter().filter_map(|path| path.parent()).collect();
    let mut removed = 0;
    while let Some(dir) = dirs.pop_last() {
        if dir == root || !dir.starts_with(root) {
            continue;
        }
        if fs::remove_dir(dir).is_ok() {
            removed += 1;
            if let Some(parent) = dir.parent() {
                dirs.insert(parent);
            }
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Trees {
        _temp_dir: tempfile::TempDir,
        duplicates: PathBuf,
        originals: PathBuf,
    }

    fn trees() -> Trees {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let (duplicates, originals) = (root.join("duplicates"), root.join("originals"));
        fs::create_dir(&duplicates).unwrap();
        fs::create_dir(&originals).unwrap();
        Trees {
            _temp_dir: tmp,
            duplicates,
            originals,
        }
    }

    fn pair(trees: &Trees, duplicate: &str, text: &str) -> Match {
        let duplicate = trees.duplicates.join(duplicate);
        fs::create_dir_all(duplicate.parent().unwrap()).unwrap();
        fs::write(&duplicate, text).unwrap();
        let original = trees.originals.join("original");
        fs::write(&original, text).unwrap();
        Match {
            duplicate,
            original,
            size_bytes: text.len() as u64,
        }
    }

    #[test]
    fn delete_removes_the_duplicate_only() {
        let t = trees();
        let m = pair(&t, "a", "same");
        apply(Mode::Delete, &t.duplicates, &m).unwrap();
        assert!(!m.duplicate.exists());
        assert_eq!(fs::read_to_string(&m.original).unwrap(), "same");
    }

    #[cfg(unix)]
    #[test]
    fn symlink_points_at_the_original() {
        let t = trees();
        let m = pair(&t, "sub/a", "same");
        apply(Mode::Symlink, &t.duplicates, &m).unwrap();
        let meta = fs::symlink_metadata(&m.duplicate).unwrap();
        assert!(meta.file_type().is_symlink());
        assert_eq!(fs::read_link(&m.duplicate).unwrap(), m.original);
        assert_eq!(fs::read_to_string(&m.duplicate).unwrap(), "same");
        assert_eq!(fs::read_dir(t.duplicates.join("sub")).unwrap().count(), 1);
    }

    #[test]
    fn hardlink_shares_the_inode() {
        let t = trees();
        let m = pair(&t, "a", "same");
        apply(Mode::Hardlink, &t.duplicates, &m).unwrap();
        let duplicate = device_and_inode(&fs::metadata(&m.duplicate).unwrap());
        let original = device_and_inode(&fs::metadata(&m.original).unwrap());
        assert_eq!(duplicate, original);
        assert!(matches!(
            apply(Mode::Delete, &t.duplicates, &m),
            Err(ApplyError::SameFile)
        ));
        assert!(m.duplicate.exists());
    }

    #[test]
    fn changed_content_is_refused_in_every_mode() {
        for mode in Mode::ALL {
            let t = trees();
            let m = pair(&t, "a", "same");
            fs::write(&m.duplicate, "diff").unwrap();
            assert!(
                matches!(apply(mode, &t.duplicates, &m), Err(ApplyError::Changed(path)) if path == m.original)
            );
            assert_eq!(fs::read_to_string(&m.duplicate).unwrap(), "diff");
        }
    }

    #[test]
    fn paths_outside_the_root_are_refused() {
        let t = trees();
        let mut m = pair(&t, "a", "same");
        assert!(matches!(
            apply(Mode::Delete, &t.originals, &m),
            Err(ApplyError::OutsideRoot)
        ));
        m.duplicate = t.duplicates.clone();
        assert!(matches!(
            apply(Mode::Delete, &t.duplicates, &m),
            Err(ApplyError::OutsideRoot)
        ));
    }

    #[test]
    fn missing_files_are_errors() {
        let t = trees();
        let m = pair(&t, "a", "same");
        fs::remove_file(&m.original).unwrap();
        assert!(matches!(
            apply(Mode::Delete, &t.duplicates, &m),
            Err(ApplyError::Original { path, .. }) if path == m.original
        ));
        assert!(m.duplicate.exists());
        fs::remove_file(&m.duplicate).unwrap();
        assert!(matches!(
            apply(Mode::Delete, &t.duplicates, &m),
            Err(ApplyError::Io(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_never_acted_on() {
        let t = trees();
        let m = pair(&t, "a", "same");
        let target = t.duplicates.join("target");
        fs::write(&target, "same").unwrap();
        fs::remove_file(&m.duplicate).unwrap();
        std::os::unix::fs::symlink(&target, &m.duplicate).unwrap();
        assert!(matches!(
            apply(Mode::Delete, &t.duplicates, &m),
            Err(ApplyError::NotAFile)
        ));
        fs::remove_file(&m.original).unwrap();
        std::os::unix::fs::symlink(&target, &m.original).unwrap();
        fs::remove_file(&m.duplicate).unwrap();
        fs::write(&m.duplicate, "same").unwrap();
        assert!(matches!(
            apply(Mode::Delete, &t.duplicates, &m),
            Err(ApplyError::OriginalNotAFile(path)) if path == m.original
        ));
        assert!(target.exists());
    }

    #[test]
    fn a_leftover_temporary_name_blocks_the_replacement() {
        let t = trees();
        let m = pair(&t, "a", "same");
        fs::write(t.duplicates.join(".a.hx-dedup-tmp"), "someone's").unwrap();
        let err = apply(Mode::Hardlink, &t.duplicates, &m).unwrap_err();
        assert!(matches!(err, ApplyError::Link(_)), "{err:?}");
        assert_eq!(fs::read_to_string(&m.duplicate).unwrap(), "same");
        assert_eq!(
            fs::read_to_string(t.duplicates.join(".a.hx-dedup-tmp")).unwrap(),
            "someone's"
        );
    }

    #[test]
    fn temporary_name_is_hidden_and_next_to_the_file() {
        assert_eq!(
            temporary_path(Path::new("/d/sub/IMG 1.jpg")),
            Some(PathBuf::from("/d/sub/.IMG 1.jpg.hx-dedup-tmp"))
        );
    }

    #[test]
    fn emptied_directories_are_removed_up_to_the_root() {
        let t = trees();
        let root = &t.duplicates;
        for dir in ["a/b/c", "keep/full", "was-empty", "a/also-empty"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        fs::write(root.join("keep/full/x"), "x").unwrap();
        fs::write(root.join("keep/y"), "y").unwrap();
        let deleted = [
            root.join("a/b/c/f1"),
            root.join("keep/f2"),
            root.join("top"),
        ];
        assert_eq!(remove_emptied_dirs(root, &deleted), 2);
        assert!(!root.join("a/b").exists());
        assert!(root.join("a/also-empty").is_dir());
        assert!(root.join("was-empty").is_dir());
        assert!(root.join("keep/full/x").exists());
        assert!(root.is_dir());
    }
}
