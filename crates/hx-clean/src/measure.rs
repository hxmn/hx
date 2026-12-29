//! Disk usage of candidate directories (ADR-0005, "Size").

use std::fs;
use std::path::Path;

use rayon::prelude::*;

use crate::model::Artifact;

/// Disk usage of `path` and everything below it. Symlinks are not followed.
/// Unreadable entries count as zero.
#[must_use]
pub fn measure_dir(path: &Path) -> u64 {
    let own = fs::symlink_metadata(path).map_or(0, |m| disk_usage(&m));
    own + measure_children(path)
}

fn measure_children(dir: &Path) -> u64 {
    let Ok(read) = fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0;
    for entry in read.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        total += disk_usage(&meta);
        if meta.is_dir() {
            total += measure_children(&entry.path());
        }
    }
    total
}

#[cfg(unix)]
fn disk_usage(metadata: &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    metadata.blocks() * 512
}

#[cfg(not(unix))]
fn disk_usage(metadata: &fs::Metadata) -> u64 {
    metadata.len()
}

/// Sets `size_bytes` on every artifact.
pub fn measure(artifacts: &mut [Artifact]) {
    artifacts
        .par_iter_mut()
        .for_each(|artifact| artifact.size_bytes = measure_dir(&artifact.path));
}

#[cfg(test)]
mod tests;
