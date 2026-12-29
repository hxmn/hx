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
mod tests;
