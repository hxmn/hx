//! Deleting a duplicate, or replacing it with a link to its original
//! (ADR-0008). Every action is preceded by checks that do not trust the
//! scan or the cache.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::hash::same_content;
use crate::model::{Match, Mode, dev_ino};

/// Why a duplicate was left as it was. A message holds the cause.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ApplyError {
    #[error("not below the duplicates directory")]
    OutsideRoot,
    #[error("no longer a regular file")]
    NotAFile,
    #[error("the original {} is no longer a regular file", .0.display())]
    OriginalNotAFile(PathBuf),
    #[error("already the same file as the original")]
    SameFile,
    #[error("content differs from the original {}", .0.display())]
    Changed(PathBuf),
    #[error("{0}")]
    Io(String),
}

/// Checks `found` again and then deletes or replaces the duplicate. Nothing
/// is changed when a check fails. `root` is the canonical duplicates
/// directory.
pub fn apply(mode: Mode, root: &Path, found: &Match) -> Result<(), ApplyError> {
    let (dup, original) = (&found.duplicate, &found.original);
    if dup == root || !dup.starts_with(root) {
        return Err(ApplyError::OutsideRoot);
    }
    let dup_meta = fs::symlink_metadata(dup).map_err(io_error)?;
    if !dup_meta.is_file() {
        return Err(ApplyError::NotAFile);
    }
    let orig_meta = fs::symlink_metadata(original)
        .map_err(|err| ApplyError::Io(format!("original {}: {err}", original.display())))?;
    if !orig_meta.is_file() {
        return Err(ApplyError::OriginalNotAFile(original.clone()));
    }
    let (dup_id, orig_id) = (dev_ino(&dup_meta), dev_ino(&orig_meta));
    if dup_id.1 != 0 && dup_id == orig_id {
        return Err(ApplyError::SameFile);
    }
    if !same_content(dup, original).map_err(io_error)? {
        return Err(ApplyError::Changed(original.clone()));
    }
    match mode {
        Mode::Delete => fs::remove_file(dup).map_err(io_error),
        Mode::Symlink => replace(dup, |tmp| symlink(original, tmp)),
        Mode::Hardlink => replace(dup, |tmp| fs::hard_link(original, tmp)),
    }
}

/// Creates the replacement under a temporary name next to `path`, then
/// renames it over `path`, so `path` never goes missing.
fn replace(path: &Path, create: impl FnOnce(&Path) -> io::Result<()>) -> Result<(), ApplyError> {
    let tmp = temporary_name(path).ok_or(ApplyError::NotAFile)?;
    create(&tmp).map_err(|err| ApplyError::Io(format!("cannot create the link: {err}")))?;
    fs::rename(&tmp, path).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        io_error(err)
    })
}

/// `dir/.name.hx-dedup-tmp` for `dir/name`.
pub fn temporary_name(path: &Path) -> Option<PathBuf> {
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

fn io_error(err: io::Error) -> ApplyError {
    ApplyError::Io(err.to_string())
}

/// Removes the directories below `root` that deleting `deleted` left
/// empty: each file's directory and then its parents, up to but not
/// including `root`, stopping at the first that is not empty. Returns how
/// many were removed.
pub fn remove_emptied_dirs(root: &Path, deleted: &[PathBuf]) -> usize {
    let mut dirs: BTreeSet<&Path> = deleted.iter().filter_map(|path| path.parent()).collect();
    let mut removed = 0;
    // Deepest first, so a parent is tried after its children.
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
        _tmp: tempfile::TempDir,
        dups: PathBuf,
        origs: PathBuf,
    }

    fn trees() -> Trees {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let (dups, origs) = (root.join("dups"), root.join("origs"));
        fs::create_dir(&dups).unwrap();
        fs::create_dir(&origs).unwrap();
        Trees {
            _tmp: tmp,
            dups,
            origs,
        }
    }

    /// A duplicate and an original with the same text.
    fn pair(t: &Trees, dup: &str, text: &str) -> Match {
        let duplicate = t.dups.join(dup);
        fs::create_dir_all(duplicate.parent().unwrap()).unwrap();
        fs::write(&duplicate, text).unwrap();
        let original = t.origs.join("original");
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
        apply(Mode::Delete, &t.dups, &m).unwrap();
        assert!(!m.duplicate.exists());
        assert_eq!(fs::read_to_string(&m.original).unwrap(), "same");
    }

    #[cfg(unix)]
    #[test]
    fn symlink_points_at_the_original() {
        let t = trees();
        let m = pair(&t, "sub/a", "same");
        apply(Mode::Symlink, &t.dups, &m).unwrap();
        let meta = fs::symlink_metadata(&m.duplicate).unwrap();
        assert!(meta.file_type().is_symlink());
        assert_eq!(fs::read_link(&m.duplicate).unwrap(), m.original);
        assert_eq!(fs::read_to_string(&m.duplicate).unwrap(), "same");
        // Nothing else is left in the directory.
        assert_eq!(fs::read_dir(t.dups.join("sub")).unwrap().count(), 1);
    }

    #[test]
    fn hardlink_shares_the_inode() {
        let t = trees();
        let m = pair(&t, "a", "same");
        apply(Mode::Hardlink, &t.dups, &m).unwrap();
        let dup = dev_ino(&fs::metadata(&m.duplicate).unwrap());
        let orig = dev_ino(&fs::metadata(&m.original).unwrap());
        assert_eq!(dup, orig);
        // Applying again is refused: it is the same file now.
        assert_eq!(apply(Mode::Delete, &t.dups, &m), Err(ApplyError::SameFile));
        assert!(m.duplicate.exists());
    }

    #[test]
    fn changed_content_is_refused_in_every_mode() {
        for mode in Mode::ALL {
            let t = trees();
            let m = pair(&t, "a", "same");
            fs::write(&m.duplicate, "diff").unwrap();
            assert_eq!(
                apply(mode, &t.dups, &m),
                Err(ApplyError::Changed(m.original.clone()))
            );
            assert_eq!(fs::read_to_string(&m.duplicate).unwrap(), "diff");
        }
    }

    #[test]
    fn paths_outside_the_root_are_refused() {
        let t = trees();
        let mut m = pair(&t, "a", "same");
        assert_eq!(
            apply(Mode::Delete, &t.origs, &m),
            Err(ApplyError::OutsideRoot)
        );
        m.duplicate = t.dups.clone();
        assert_eq!(
            apply(Mode::Delete, &t.dups, &m),
            Err(ApplyError::OutsideRoot)
        );
    }

    #[test]
    fn missing_files_are_errors() {
        let t = trees();
        let m = pair(&t, "a", "same");
        fs::remove_file(&m.original).unwrap();
        assert!(matches!(
            apply(Mode::Delete, &t.dups, &m),
            Err(ApplyError::Io(message)) if message.starts_with("original ")
        ));
        assert!(m.duplicate.exists());
        fs::remove_file(&m.duplicate).unwrap();
        assert!(matches!(
            apply(Mode::Delete, &t.dups, &m),
            Err(ApplyError::Io(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_never_acted_on() {
        let t = trees();
        let m = pair(&t, "a", "same");
        let target = t.dups.join("target");
        fs::write(&target, "same").unwrap();
        fs::remove_file(&m.duplicate).unwrap();
        std::os::unix::fs::symlink(&target, &m.duplicate).unwrap();
        assert_eq!(apply(Mode::Delete, &t.dups, &m), Err(ApplyError::NotAFile));
        fs::remove_file(&m.original).unwrap();
        std::os::unix::fs::symlink(&target, &m.original).unwrap();
        fs::remove_file(&m.duplicate).unwrap();
        fs::write(&m.duplicate, "same").unwrap();
        assert_eq!(
            apply(Mode::Delete, &t.dups, &m),
            Err(ApplyError::OriginalNotAFile(m.original.clone()))
        );
        assert!(target.exists());
    }

    #[test]
    fn a_leftover_temporary_name_blocks_the_replacement() {
        let t = trees();
        let m = pair(&t, "a", "same");
        fs::write(t.dups.join(".a.hx-dedup-tmp"), "someone's").unwrap();
        let err = apply(Mode::Hardlink, &t.dups, &m).unwrap_err();
        assert!(
            matches!(err, ApplyError::Io(ref message) if message.starts_with("cannot create the link"))
        );
        assert_eq!(fs::read_to_string(&m.duplicate).unwrap(), "same");
        assert_eq!(
            fs::read_to_string(t.dups.join(".a.hx-dedup-tmp")).unwrap(),
            "someone's"
        );
    }

    #[test]
    fn temporary_name_is_hidden_and_next_to_the_file() {
        assert_eq!(
            temporary_name(Path::new("/d/sub/IMG 1.jpg")),
            Some(PathBuf::from("/d/sub/.IMG 1.jpg.hx-dedup-tmp"))
        );
    }

    #[test]
    fn emptied_directories_are_removed_up_to_the_root() {
        let t = trees();
        let root = &t.dups;
        for dir in ["a/b/c", "keep/full", "was-empty", "a/also-empty"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        fs::write(root.join("keep/full/x"), "x").unwrap();
        fs::write(root.join("keep/y"), "y").unwrap();
        // The files were in a/b/c and keep; they are gone now.
        let deleted = [
            root.join("a/b/c/f1"),
            root.join("keep/f2"),
            root.join("top"),
        ];
        assert_eq!(remove_emptied_dirs(root, &deleted), 2);
        assert!(!root.join("a/b").exists());
        // `a` still holds a directory that was empty before.
        assert!(root.join("a/also-empty").is_dir());
        assert!(root.join("was-empty").is_dir());
        assert!(root.join("keep/full/x").exists());
        assert!(root.is_dir());
    }
}
