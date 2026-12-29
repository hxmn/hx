//! File contents: their hash, and a byte-for-byte comparison.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

/// A BLAKE3 hash of a file's content.
pub use blake3::Hash;

const CHUNK_SIZE: usize = 64 * 1024;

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

/// Whether the two files have exactly the same bytes.
///
/// # Errors
///
/// Fails when either file cannot be opened or read.
pub fn has_same_content(first: &Path, second: &Path) -> io::Result<bool> {
    let (a, b) = (File::open(first)?, File::open(second)?);
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    let mut chunk_a = Vec::with_capacity(CHUNK_SIZE);
    let mut chunk_b = Vec::with_capacity(CHUNK_SIZE);
    loop {
        read_chunk(&a, &mut chunk_a)?;
        read_chunk(&b, &mut chunk_b)?;
        if chunk_a != chunk_b {
            return Ok(false);
        }
        if chunk_a.len() < CHUNK_SIZE {
            return Ok(true);
        }
    }
}

fn read_chunk(file: &File, chunk: &mut Vec<u8>) -> io::Result<()> {
    chunk.clear();
    file.take(CHUNK_SIZE as u64).read_to_end(chunk)?;
    Ok(())
}

#[cfg(test)]
mod tests;
