//! Finding the files below one directory that have the same content as
//! another file there (ADR-0020).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::cache::HashCache;
use crate::find::{FindOptions, Found, Progress, hash_all};
use crate::hash::Hash;
use crate::model::{Match, ScannedFile};
use crate::walk::walk;

pub(crate) fn find_in_dir(
    dir: &Path,
    options: &FindOptions,
    cache: &mut HashCache,
    progress: &(dyn Fn(Progress) + Sync),
) -> Found {
    let walked = walk(dir, options.hidden);
    let mut found = Found {
        warnings: walked.warnings,
        ..Found::default()
    };
    let seen: HashSet<&Path> = walked.files.iter().map(|f| f.path.as_path()).collect();
    cache.prune(&[dir.to_path_buf()], |path| seen.contains(path));

    let files: Vec<&ScannedFile> = walked
        .files
        .iter()
        .filter(|file| file.size >= options.min_size)
        .collect();
    found.duplicate_files = files.len();
    found.original_files = files.len();

    let mut by_size: HashMap<u64, Vec<&ScannedFile>> = HashMap::new();
    for file in files {
        by_size.entry(file.size).or_default().push(file);
    }
    let candidates: Vec<&ScannedFile> = by_size
        .into_values()
        .filter(|files| files.len() > 1)
        .flatten()
        .collect();
    let hashes = hash_all(candidates.iter().copied(), cache, progress, &mut found);

    let mut by_hash: HashMap<Hash, Vec<&ScannedFile>> = HashMap::new();
    for file in candidates {
        if let Some(hash) = hashes.get(file.path.as_path()) {
            by_hash.entry(*hash).or_default().push(file);
        }
    }
    for files in by_hash.values() {
        let Some(original) = files.iter().min_by_key(|file| rank(file)) else {
            continue;
        };
        for file in files.iter().filter(|file| file.path != original.path) {
            if file.is_same_file(original) {
                found.already_linked += 1;
                continue;
            }
            found.matches.push(Match {
                duplicate: file.path.clone(),
                original: original.path.clone(),
                size_bytes: file.size,
            });
        }
    }
    found.matches.sort_by(|a, b| a.duplicate.cmp(&b.duplicate));
    found.warnings.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

// Shortest path, then oldest, then first by path: docs/adrs/ADR-0020-dedup-single-directory.md
fn rank(file: &ScannedFile) -> (usize, u64, &Path) {
    (
        file.path.to_string_lossy().chars().count(),
        file.modified_nanos.unwrap_or(u64::MAX),
        &file.path,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find::find_matches;
    use crate::model::Dirs;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime};

    fn temp_root() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        (tmp, root)
    }

    fn write(root: &Path, relative: &str, text: &str, unix_secs: u64) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(unix_secs))
            .unwrap();
    }

    fn run(root: &Path, cache: &mut HashCache) -> Found {
        let options = FindOptions {
            dirs: &Dirs::Single(root.to_path_buf()),
            hidden: false,
            min_size: 1,
        };
        find_matches(&options, cache, &|_| {})
    }

    fn pairs(found: &Found, root: &Path) -> Vec<(String, String)> {
        let relative = |path: &Path| path.strip_prefix(root).unwrap().display().to_string();
        found
            .matches
            .iter()
            .map(|m| (relative(&m.duplicate), relative(&m.original)))
            .collect()
    }

    #[test]
    fn the_shortest_path_wins_even_when_newer() {
        let (_tmp, root) = temp_root();
        write(&root, "photo.jpg", "photo", 300);
        write(&root, "photo copy.jpg", "photo", 100);
        write(&root, "backup/photo.jpg", "photo", 200);
        write(&root, "other.jpg", "other", 100);
        let found = run(&root, &mut HashCache::new());
        assert_eq!(
            pairs(&found, &root),
            [
                ("backup/photo.jpg".into(), "photo.jpg".into()),
                ("photo copy.jpg".into(), "photo.jpg".into()),
            ]
        );
        assert_eq!((found.duplicate_files, found.original_files), (4, 4));
        assert_eq!(found.warnings, []);
    }

    #[test]
    fn length_is_counted_in_characters() {
        let (_tmp, root) = temp_root();
        write(&root, "жжж", "same", 200);
        write(&root, "long", "same", 100);
        let found = run(&root, &mut HashCache::new());
        assert_eq!(pairs(&found, &root), [("long".into(), "жжж".into())]);
    }

    #[test]
    fn the_oldest_wins_among_paths_of_one_length() {
        let (_tmp, root) = temp_root();
        write(&root, "a/x", "same", 300);
        write(&root, "b/x", "same", 100);
        write(&root, "c/x", "same", 200);
        let found = run(&root, &mut HashCache::new());
        assert_eq!(
            pairs(&found, &root),
            [("a/x".into(), "b/x".into()), ("c/x".into(), "b/x".into())]
        );
    }

    #[test]
    fn the_first_by_path_wins_when_length_and_age_are_equal() {
        let (_tmp, root) = temp_root();
        write(&root, "b", "same", 100);
        write(&root, "a", "same", 100);
        let found = run(&root, &mut HashCache::new());
        assert_eq!(pairs(&found, &root), [("b".into(), "a".into())]);
    }

    #[test]
    fn files_of_a_unique_size_are_not_read() {
        let (_tmp, root) = temp_root();
        write(&root, "a", "one", 100);
        write(&root, "b", "three", 100);
        let found = run(&root, &mut HashCache::new());
        assert_eq!(found.matches, []);
        assert_eq!(found.hashed, 0);
    }

    #[cfg(unix)]
    #[test]
    fn hard_links_of_the_original_are_counted_not_listed() {
        let (_tmp, root) = temp_root();
        write(&root, "a", "linked", 100);
        fs::hard_link(root.join("a"), root.join("link")).unwrap();
        write(&root, "copy", "linked", 100);
        let found = run(&root, &mut HashCache::new());
        assert_eq!(pairs(&found, &root), [("copy".into(), "a".into())]);
        assert_eq!(found.already_linked, 1);
    }

    #[test]
    fn a_second_run_uses_the_cache_and_drops_missing_files() {
        let (_tmp, root) = temp_root();
        write(&root, "a", "alpha", 100);
        write(&root, "b", "alpha", 100);
        let mut cache = HashCache::new();
        assert_eq!(run(&root, &mut cache).hashed, 2);
        let found = run(&root, &mut cache);
        assert_eq!((found.hashed, found.cache_hits), (0, 2));
        fs::remove_file(root.join("b")).unwrap();
        run(&root, &mut cache);
        assert_eq!(cache.len(), 1);
    }
}
