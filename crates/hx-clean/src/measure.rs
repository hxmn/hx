//! Disk usage of candidate directories (ADR-0005, "Size").

use std::fs;
use std::path::Path;

use rayon::prelude::*;

use crate::model::Artifact;

/// Disk usage of `path` and everything below it. Symlinks are not followed.
/// Unreadable entries count as zero.
pub fn dir_size(path: &Path) -> u64 {
    let own = fs::symlink_metadata(path)
        .map(|m| disk_usage(&m))
        .unwrap_or(0);
    own + children_size(path)
}

fn children_size(dir: &Path) -> u64 {
    let Ok(read) = fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0;
    for entry in read.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        total += disk_usage(&meta);
        if meta.is_dir() {
            total += children_size(&entry.path());
        }
    }
    total
}

#[cfg(unix)]
fn disk_usage(meta: &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.blocks() * 512
}

#[cfg(not(unix))]
fn disk_usage(meta: &fs::Metadata) -> u64 {
    meta.len()
}

/// Sets `size_bytes` on every artifact, measuring them in parallel.
pub fn measure(artifacts: &mut [Artifact]) {
    artifacts
        .par_iter_mut()
        .for_each(|artifact| artifact.size_bytes = dir_size(&artifact.path));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    // Block counts depend on the filesystem, so these tests compare sizes and
    // never assert an exact number.

    #[test]
    fn sizes() {
        let tmp = tempfile::tempdir().unwrap();
        let r = tmp.path();
        fs::create_dir_all(r.join("big")).unwrap();
        fs::write(r.join("big/f"), vec![7u8; 1 << 20]).unwrap();
        fs::create_dir_all(r.join("small")).unwrap();
        fs::write(r.join("small/f"), b"x").unwrap();
        assert!(dir_size(&r.join("big")) >= 1 << 20);
        assert!(dir_size(&r.join("big")) > dir_size(&r.join("small")));
        assert_eq!(dir_size(&r.join("missing")), 0);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_targets_are_not_counted() {
        let tmp = tempfile::tempdir().unwrap();
        let r = tmp.path();
        fs::write(r.join("big"), vec![7u8; 1 << 20]).unwrap();
        fs::create_dir_all(r.join("links")).unwrap();
        std::os::unix::fs::symlink(r.join("big"), r.join("links/big")).unwrap();
        assert!(dir_size(&r.join("links")) < 1 << 20);
    }

    #[test]
    fn measure_fills_sizes() {
        let tmp = tempfile::tempdir().unwrap();
        let r = tmp.path();
        let mut artifacts: Vec<Artifact> = ["a", "b"]
            .iter()
            .map(|name| {
                let path = r.join(name);
                fs::create_dir_all(&path).unwrap();
                fs::write(path.join("f"), vec![1u8; 64 * 1024]).unwrap();
                Artifact {
                    path,
                    dir_name: name.to_string(),
                    rule: "test".into(),
                    project: PathBuf::from(r),
                    last_modified: None,
                    size_bytes: 0,
                }
            })
            .collect();
        measure(&mut artifacts);
        for artifact in &artifacts {
            assert!(artifact.size_bytes >= 64 * 1024, "{artifact:?}");
        }
    }
}
