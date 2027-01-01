//! The hash of a file's content.

use std::fs::File;
use std::io;
use std::path::Path;

/// A BLAKE3 hash of a file's content.
pub use blake3::Hash;

/// The BLAKE3 hash of the file at `path`.
///
/// # Errors
///
/// Fails when the file cannot be opened or read.
pub fn hash_file(path: &Path) -> io::Result<Hash> {
    let mut hasher = blake3::Hasher::new();
    hasher.update_reader(File::open(path)?)?;
    Ok(hasher.finalize())
}

#[cfg(test)]
mod tests;
