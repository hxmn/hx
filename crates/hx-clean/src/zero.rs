//! Finding and deleting files in which every byte is zero (ADR-0019).

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use rayon::prelude::*;

use crate::model::{ScannedFile, Warning};

const CHUNK_SIZE: usize = 64 * 1024;

static ZEROS: [u8; CHUNK_SIZE] = [0; CHUNK_SIZE];

/// The zero files among the scanned ones.
#[derive(Debug, Default)]
pub struct ZeroFiles {
    /// Files with only zero bytes, in the order of the scan.
    pub files: Vec<ScannedFile>,
    /// Files that could not be read.
    pub warnings: Vec<Warning>,
}

/// Why a zero file was not deleted.
#[derive(Debug, thiserror::Error)]
pub enum ZeroError {
    /// The file was replaced by a directory or a symlink since the scan.
    #[error("{} is no longer a regular file", .0.display())]
    NotAFile(PathBuf),
    /// The file has other content than during the scan.
    #[error("{} no longer has only zero bytes", .0.display())]
    NotZero(PathBuf),
    /// The file cannot be examined, read or removed.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Whether the file has content and every byte of it is zero. Reads up to the
/// first other byte.
///
/// # Errors
///
/// Fails when the file cannot be opened or read.
pub fn has_only_zeros(path: &Path) -> io::Result<bool> {
    let mut file = File::open(path)?;
    let mut buffer = vec![0; CHUNK_SIZE];
    let mut has_content = false;
    loop {
        let count = match file.read(&mut buffer) {
            Ok(count) => count,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        };
        if count == 0 {
            return Ok(has_content);
        }
        has_content = true;
        if buffer.get(..count) != ZEROS.get(..count) {
            return Ok(false);
        }
    }
}

/// Reads `files` and keeps those with only zero bytes. `progress` is called
/// after each file with the number of files read so far.
pub fn find_zero_files(files: Vec<ScannedFile>, progress: &(dyn Fn(usize) + Sync)) -> ZeroFiles {
    let done = AtomicUsize::new(0);
    let checked: Vec<(ScannedFile, io::Result<bool>)> = files
        .into_par_iter()
        .map(|file| {
            let is_zero = has_only_zeros(&file.path);
            progress(done.fetch_add(1, Ordering::Relaxed) + 1);
            (file, is_zero)
        })
        .filter(|(_, is_zero)| !matches!(is_zero, Ok(false)))
        .collect();

    let mut found = ZeroFiles::default();
    for (file, is_zero) in checked {
        match is_zero {
            Ok(_) => found.files.push(file),
            Err(err) => found.warnings.push(Warning::new(&file.path, &err)),
        }
    }
    found
}

/// Removes a zero file, after reading it once more.
///
/// # Errors
///
/// Fails when the path is no regular file any more, when it has other content
/// by now, or when it cannot be read or removed.
pub fn delete_zero_file(file: &ScannedFile) -> Result<(), ZeroError> {
    let path = &file.path;
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(ZeroError::NotAFile(path.clone()));
    }
    if !has_only_zeros(path)? {
        return Err(ZeroError::NotZero(path.clone()));
    }
    fs::remove_file(path)?;
    Ok(())
}

#[cfg(test)]
mod tests;
