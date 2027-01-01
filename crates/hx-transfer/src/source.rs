//! The sources and the destination as they were typed (ADR-0018).

use std::fs;
use std::io;
use std::path::{Path, PathBuf, absolute};

use crate::model::Action;
use crate::plan::PlanOptions;

/// Why nothing can be done.
#[derive(Debug, thiserror::Error)]
pub enum PlanError {
    /// A source is missing or cannot be examined.
    #[error("cannot read {}", path.display())]
    Source {
        /// The source.
        path: PathBuf,
        /// What the system reported.
        source: io::Error,
    },
    /// The destination must be a directory and is not.
    #[error("{} is not a directory", .0.display())]
    NotDirectory(PathBuf),
    /// The directory around the destination is missing.
    #[error("cannot use {} as the destination", path.display())]
    Destination {
        /// The destination.
        path: PathBuf,
        /// What the system reported.
        source: io::Error,
    },
    /// A directory would end up inside itself.
    #[error("{} is inside {}, or the same directory", target.display(), source_dir.display())]
    IntoItself {
        /// The source directory.
        source_dir: PathBuf,
        /// Where it would go.
        target: PathBuf,
    },
}

pub(crate) struct Source {
    pub(crate) path: PathBuf,
    pub(crate) metadata: fs::Metadata,
    pub(crate) target: PathBuf,
    pub(crate) is_content: bool,
}

pub(crate) fn read_source(
    typed: &Path,
    options: &PlanOptions,
    destination: &Path,
    is_dir: bool,
) -> Result<Source, PlanError> {
    let path = absolute_path(typed)?;
    let error = |source| PlanError::Source {
        path: path.clone(),
        source,
    };
    let mut metadata = fs::symlink_metadata(&path).map_err(error)?;
    let is_followed = options.action == Action::Copy || options.has_format() && path.is_dir();
    if metadata.is_symlink() && is_followed {
        metadata = fs::metadata(&path).map_err(error)?;
    }
    let is_content = typed.file_name().is_none() || ends_with(typed, "/.");
    let target = match path.file_name() {
        Some(name) if (is_dir && !is_content) || options.has_format() => destination.join(name),
        _ => destination.to_path_buf(),
    };
    if !is_dir && !options.has_format() {
        if ends_with(options.destination, "/") && !metadata.is_dir() {
            return Err(PlanError::NotDirectory(destination.to_path_buf()));
        }
        real_path(destination).map_err(|source| PlanError::Destination {
            path: destination.to_path_buf(),
            source,
        })?;
    }
    Ok(Source {
        path,
        metadata,
        target,
        is_content,
    })
}

pub(crate) fn absolute_path(path: &Path) -> Result<PathBuf, PlanError> {
    absolute(path).map_err(|source| PlanError::Source {
        path: path.to_path_buf(),
        source,
    })
}

pub(crate) fn real_path(path: &Path) -> io::Result<PathBuf> {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) if !path.exists() => Ok(fs::canonicalize(parent)?.join(name)),
        _ => fs::canonicalize(path),
    }
}

pub(crate) fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn ends_with(path: &Path, suffix: &str) -> bool {
    path.as_os_str()
        .as_encoded_bytes()
        .ends_with(suffix.as_bytes())
}
