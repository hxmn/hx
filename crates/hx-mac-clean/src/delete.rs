//! Permanent removal of a confirmed item (ADR-0007).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::locations::{LEFTOVER_LOCATIONS, STALE_LOCATIONS, is_protected};

/// Why an item was not deleted, or not completely.
#[derive(Debug, thiserror::Error)]
pub enum DeleteError {
    /// The path is not directly inside a location that is scanned.
    #[error("{} is not an entry of a scanned directory below {}", path.display(), home.display())]
    OutsideLocations {
        /// The path that was refused.
        path: PathBuf,
        /// The home directory the locations are in.
        home: PathBuf,
    },
    /// The name is one that is never deleted.
    #[error("{} has a protected or hidden name", .0.display())]
    Protected(PathBuf),
    /// The item was replaced by a symlink since the scan.
    #[error("{} is a symbolic link", .0.display())]
    Symlink(PathBuf),
    /// The item cannot be examined or removed.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Deletes `path` for good: a file, or a directory with everything in it.
///
/// Refuses a path that is not directly inside one of the locations below
/// `home`, that has a protected or hidden name, or that is a symlink. `home`
/// must be the path the items were found under.
///
/// # Errors
///
/// Fails when one of those checks does, or when something cannot be removed. In
/// the second case part of a directory may already be gone.
pub fn delete(home: &Path, path: &Path) -> Result<(), DeleteError> {
    let name = entry_name(home, path).ok_or_else(|| DeleteError::OutsideLocations {
        path: path.to_path_buf(),
        home: home.to_path_buf(),
    })?;
    if name.starts_with('.') || is_protected(&name) {
        return Err(DeleteError::Protected(path.to_path_buf()));
    }
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        return Err(DeleteError::Symlink(path.to_path_buf()));
    }
    if meta.is_dir() {
        fs::remove_dir_all(path)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn entry_name(home: &Path, path: &Path) -> Option<String> {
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
mod tests;
