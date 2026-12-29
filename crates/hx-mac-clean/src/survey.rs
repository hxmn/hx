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
pub(crate) mod tests {
    use super::*;

    pub(crate) const DAY: Duration = Duration::from_hours(24);

    /// Sets the modification time of `path` and of everything below it to
    /// `days` days ago. Call it after the tree is complete: creating an
    /// entry in a directory makes that directory look modified again.
    pub(crate) fn age_tree(path: &Path, days: u64) {
        let meta = fs::symlink_metadata(path).unwrap();
        if meta.is_dir() {
            for entry in fs::read_dir(path).unwrap() {
                age_tree(&entry.unwrap().path(), days);
            }
        }
        if !meta.file_type().is_symlink() {
            let time = SystemTime::now() - Duration::from_secs(days * 86_400);
            fs::File::open(path).unwrap().set_modified(time).unwrap();
        }
    }

    pub(crate) fn write(path: &Path, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![7u8; bytes]).unwrap();
    }

    fn days_old(time: Option<SystemTime>) -> u64 {
        SystemTime::now()
            .duration_since(time.expect("no time"))
            .unwrap()
            .as_secs()
            / 86_400
    }

    #[test]
    fn sums_sizes_of_a_tree() {
        let tmp = tempfile::tempdir().unwrap();
        let r = tmp.path();
        write(&r.join("big/a/b/f"), 1 << 20);
        write(&r.join("small/f"), 1);
        let big = survey(&r.join("big"));
        let small = survey(&r.join("small"));
        assert!(big.size_bytes >= 1 << 20, "{big:?}");
        assert!(big.size_bytes > small.size_bytes);
        assert_eq!(big.unreadable, 0);
    }

    #[test]
    fn surveys_a_single_file() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("f.plist");
        write(&file, 64 * 1024);
        age_tree(&file, 10);
        let found = survey(&file);
        assert!(found.size_bytes >= 64 * 1024, "{found:?}");
        assert_eq!(days_old(found.last_modified), 10);
        assert_eq!(found.unreadable, 0);
    }

    #[test]
    fn last_modified_is_the_youngest_entry_in_the_tree() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("d");
        write(&dir.join("old/f"), 1);
        write(&dir.join("deep/er/recent"), 1);
        age_tree(&dir, 400);
        assert_eq!(days_old(survey(&dir).last_modified), 400);
        age_tree(&dir.join("deep/er/recent"), 5);
        assert_eq!(days_old(survey(&dir).last_modified), 5);
    }

    #[test]
    fn directory_times_count() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("d");
        write(&dir.join("sub/f"), 1);
        age_tree(&dir, 400);
        fs::remove_file(dir.join("sub/f")).unwrap();
        assert_eq!(days_old(survey(&dir).last_modified), 0);
    }

    #[test]
    fn missing_path_is_unreadable() {
        let tmp = tempfile::tempdir().unwrap();
        let found = survey(&tmp.path().join("gone"));
        assert_eq!(found.unreadable, 1);
        assert_eq!(found.size_bytes, 0);
        assert_eq!(found.last_modified, None);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_not_followed() {
        let tmp = tempfile::tempdir().unwrap();
        let r = tmp.path();
        write(&r.join("outside/big"), 1 << 20);
        fs::create_dir_all(r.join("d")).unwrap();
        std::os::unix::fs::symlink(r.join("outside"), r.join("d/link")).unwrap();
        let found = survey(&r.join("d"));
        assert!(found.size_bytes < 1 << 20, "{found:?}");
        assert_eq!(found.unreadable, 0);
    }

    #[cfg(unix)]
    #[test]
    fn counts_unreadable_directories() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("d");
        write(&dir.join("locked/f"), 1);
        write(&dir.join("open/f"), 1);
        let locked = dir.join("locked");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        let enforced = fs::read_dir(&locked).is_err();
        let found = survey(&dir);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        if enforced {
            assert_eq!(found.unreadable, 1, "{found:?}");
        }
    }

    #[test]
    fn unknown_and_future_times_are_never_old_enough() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_hours(500_000);
        assert!(is_older_than(Some(now - 30 * DAY), now, 30 * DAY));
        assert!(!is_older_than(
            Some(now - 30 * DAY + Duration::from_secs(1)),
            now,
            30 * DAY
        ));
        assert!(is_older_than(Some(now), now, Duration::ZERO));
        assert!(!is_older_than(None, now, Duration::ZERO));
        assert!(!is_older_than(Some(now + DAY), now, Duration::ZERO));
    }
}
