//! Comparing files, and clearing up after files that are gone.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const CHUNK_SIZE: usize = 64 * 1024;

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
mod tests {
    use super::*;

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

    #[test]
    fn emptied_directories_are_removed_up_to_the_root() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for dir in ["a/b/c", "keep/full", "was-empty", "a/also-empty"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        fs::write(root.join("keep/full/x"), "x").unwrap();
        fs::write(root.join("keep/y"), "y").unwrap();
        let deleted = [
            root.join("a/b/c/f1"),
            root.join("keep/f2"),
            root.join("top"),
        ];
        assert_eq!(remove_emptied_dirs(root, &deleted), 2);
        assert!(!root.join("a/b").exists());
        assert!(root.join("a/also-empty").is_dir());
        assert!(root.join("was-empty").is_dir());
        assert!(root.join("keep/full/x").exists());
        assert!(root.is_dir());
    }
}
