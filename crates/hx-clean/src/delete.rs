//! Permanent removal of a confirmed artifact directory (ADR-0005).

use std::fs;
use std::path::PathBuf;

use crate::model::Artifact;

/// Why a directory was not deleted, or not completely.
#[derive(Debug, thiserror::Error)]
pub enum DeleteError {
    /// The artifact was replaced by a file or a symlink since the scan.
    #[error("{} is no longer a directory", .0.display())]
    NotADirectory(PathBuf),
    /// The directory cannot be examined or removed.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Removes the artifact directory recursively, after checking once more that
/// it is a real directory and not a symlink.
///
/// # Errors
///
/// Fails when the path is not a directory any more, or when something in it
/// cannot be removed. In the second case part of it may already be gone.
pub fn delete(artifact: &Artifact) -> Result<(), DeleteError> {
    let meta = fs::symlink_metadata(&artifact.path)?;
    if !meta.is_dir() {
        return Err(DeleteError::NotADirectory(artifact.path.clone()));
    }
    fs::remove_dir_all(&artifact.path)?;
    Ok(())
}

#[cfg(test)]
mod tests;
