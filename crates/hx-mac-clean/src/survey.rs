//! Size and age of one file or directory tree (ADR-0006, "Size and age").

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

/// The size and the last modification of one file or directory tree.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Survey {
    /// Disk usage of the path and everything below it.
    pub size_bytes: u64,
    /// Newest modification time of the path and everything below it,
    /// directories included.
    pub last_modified: Option<SystemTime>,
    /// How many entries could not be read. When this is not zero, the size
    /// and the time are incomplete.
    pub unreadable: usize,
}

impl Survey {
    fn add(&mut self, metadata: &fs::Metadata) {
        self.size_bytes += disk_usage(metadata);
        self.last_modified = self.last_modified.max(metadata.modified().ok());
    }
}

/// Measures `path` and everything below it. Symlinks are not followed.
#[must_use]
pub fn survey(path: &Path) -> Survey {
    let mut out = Survey::default();
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            out.add(&meta);
            if meta.is_dir() {
                walk(path, &mut out);
            }
        }
        Err(_) => out.unreadable += 1,
    }
    out
}

fn walk(dir: &Path, survey: &mut Survey) {
    let Ok(read) = fs::read_dir(dir) else {
        survey.unreadable += 1;
        return;
    };
    for entry in read {
        // Does not follow symlinks: docs/adrs/ADR-0006-mac-clean-detection-and-safety.md
        let Ok((entry, meta)) = entry.and_then(|e| e.metadata().map(|m| (e, m))) else {
            survey.unreadable += 1;
            continue;
        };
        survey.add(&meta);
        if meta.is_dir() {
            walk(&entry.path(), survey);
        }
    }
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

/// True when `last_modified` is at least `min_age` before `now`. An unknown time and
/// a time in the future are never old enough.
#[must_use]
pub fn is_older_than(
    last_modified: Option<SystemTime>,
    now: SystemTime,
    min_age: Duration,
) -> bool {
    match last_modified.map(|time| now.duration_since(time)) {
        Some(Ok(age)) => age >= min_age,
        _ => false,
    }
}

#[cfg(test)]
pub(crate) mod tests;
