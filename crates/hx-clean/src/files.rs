//! Listing the files that `--zero-bytes` reads (ADR-0019, "Walk").

use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};

use crate::model::{ScannedFile, Warning};
use crate::rules::VCS_DIRS;
use crate::scan::{ScanError, ScanOptions, resolve_roots};

/// What a walk of the roots found.
#[derive(Debug, Default)]
pub struct FileScan {
    /// Canonical roots that were walked, with nested roots removed.
    pub roots: Vec<PathBuf>,
    /// Every regular file that is not empty, in no particular order.
    pub files: Vec<ScannedFile>,
    /// Files and directories that could not be read.
    pub warnings: Vec<Warning>,
}

/// Lists the regular files below `roots` that are not empty. Symlinks are
/// neither followed nor listed. Hidden files and directories are left out
/// unless `options.hidden`; version-control directories always are.
///
/// # Errors
///
/// Fails when a root does not exist or is not a directory.
pub fn scan_files(roots: &[PathBuf], options: &ScanOptions) -> Result<FileScan, ScanError> {
    let roots = resolve_roots(roots)?;
    let mut found = FileScan::default();
    let mut stack = roots.clone();
    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) => {
                found.warnings.push(Warning::new(&dir, &err));
                continue;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(err) => {
                    found.warnings.push(Warning::new(&dir, &err));
                    continue;
                }
            };
            let path = entry.path();
            if !options.hidden && is_hidden(&path) {
                continue;
            }
            match entry.metadata() {
                Ok(metadata) if metadata.is_dir() => {
                    if !is_vcs_dir(&path) && !options.exclude.contains(&path) {
                        stack.push(path);
                    }
                }
                Ok(metadata) if metadata.is_file() && metadata.len() > 0 => {
                    found.files.push(to_scanned_file(path, &metadata));
                }
                Ok(_) => {}
                Err(err) => found.warnings.push(Warning::new(&path, &err)),
            }
        }
    }
    found.roots = roots;
    Ok(found)
}

fn to_scanned_file(path: PathBuf, metadata: &Metadata) -> ScannedFile {
    ScannedFile {
        path,
        size_bytes: metadata.len(),
        last_modified: metadata.modified().ok(),
    }
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.as_encoded_bytes().starts_with(b"."))
}

fn is_vcs_dir(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| VCS_DIRS.iter().any(|vcs| name == *vcs))
}

#[cfg(test)]
mod tests;
