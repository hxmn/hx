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
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn equal_content_has_an_equal_hash() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b, c) = (
            tmp.path().join("a"),
            tmp.path().join("b"),
            tmp.path().join("c"),
        );
        fs::write(&a, b"hello").unwrap();
        fs::write(&b, b"hello").unwrap();
        fs::write(&c, b"hellO").unwrap();
        assert_eq!(hash_file(&a).unwrap(), hash_file(&b).unwrap());
        assert_ne!(hash_file(&a).unwrap(), hash_file(&c).unwrap());
        assert_eq!(hash_file(&a).unwrap(), blake3::hash(b"hello"));
    }

    #[test]
    fn hash_of_missing_file_is_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(hash_file(&tmp.path().join("missing")).is_err());
    }

    #[test]
    fn compares_bytes_across_chunks() {
        let tmp = tempfile::tempdir().unwrap();
        let big: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let (a, b, c, d) = (
            tmp.path().join("a"),
            tmp.path().join("b"),
            tmp.path().join("c"),
            tmp.path().join("d"),
        );
        fs::write(&a, &big).unwrap();
        fs::write(&b, &big).unwrap();
        let mut changed = big.clone();
        changed[150_000] ^= 1;
        fs::write(&c, &changed).unwrap();
        fs::write(&d, &big[..100]).unwrap();
        assert!(has_same_content(&a, &b).unwrap());
        assert!(!has_same_content(&a, &c).unwrap());
        assert!(!has_same_content(&a, &d).unwrap());
        fs::write(&c, vec![1u8; 64 * 1024]).unwrap();
        fs::write(&d, vec![1u8; 64 * 1024]).unwrap();
        assert!(has_same_content(&c, &d).unwrap());
        fs::write(&c, b"").unwrap();
        fs::write(&d, b"").unwrap();
        assert!(has_same_content(&c, &d).unwrap());
    }
}
