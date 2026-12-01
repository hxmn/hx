//! Finding the files below the duplicates directory whose content exists
//! below an originals directory (ADR-0008).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use rayon::prelude::*;

use crate::cache::{CacheError, HashCache};
use crate::hash::{Hash, hash_file};
use crate::model::{FileInfo, Match, Warning};
use crate::walk::walk;

/// How often the cache is saved while hashing.
const CHECKPOINT_INTERVAL: Duration = Duration::from_secs(30);

/// Files hashed between two chances to save the cache.
const CHUNK: usize = 256;

/// What to compare. Both kinds of directory must be canonical and must not
/// overlap (see [`overlapping`]).
pub struct FindOptions<'a> {
    pub duplicates: &'a Path,
    pub originals: &'a [PathBuf],
    /// Also look at hidden files and inside hidden directories.
    pub hidden: bool,
    /// Smaller files are left out on both sides.
    pub min_size: u64,
}

/// Progress of the slow part, for a progress display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// The walks are done; this many files need to be read.
    Hashing { done: usize, total: usize },
}

#[derive(Debug, Default)]
pub struct Found {
    /// Sorted by duplicate path.
    pub matches: Vec<Match>,
    /// What could not be read, from walks and hashing, sorted by path.
    pub warnings: Vec<Warning>,
    /// Files of at least the minimum size below the duplicates directory.
    pub duplicate_files: usize,
    /// The same below the originals directories.
    pub original_files: usize,
    /// Files read to compute their hash.
    pub hashed: usize,
    /// Files whose hash came from the cache.
    pub cache_hits: usize,
    /// Duplicates that are already the same file as an original.
    pub already_linked: usize,
    /// Why saving the cache failed during hashing, if it did.
    pub cache_error: Option<CacheError>,
}

/// The first originals directory that is equal to, inside or around the
/// duplicates directory.
pub fn overlapping<'a>(duplicates: &Path, originals: &'a [PathBuf]) -> Option<&'a PathBuf> {
    originals
        .iter()
        .find(|original| duplicates.starts_with(original) || original.starts_with(duplicates))
}

/// Walks both sides, hashes the files whose size occurs on both, and
/// matches them. Hashes come from and go to `cache`; entries of files no
/// longer found below the roots are dropped from it. The cache is saved
/// now and then while hashing, not at the end.
pub fn find(
    options: &FindOptions,
    cache: &mut HashCache,
    progress: &(dyn Fn(Progress) + Sync),
) -> Found {
    let mut found = Found::default();
    let dups = walk(options.duplicates, options.hidden);
    found.warnings.extend(dups.warnings);
    let mut origs: Vec<FileInfo> = Vec::new();
    for root in options.originals {
        let walked = walk(root, options.hidden);
        origs.extend(walked.files);
        found.warnings.extend(walked.warnings);
    }
    // Originals directories may be given twice or nested.
    origs.sort_by(|a, b| a.path.cmp(&b.path));
    origs.dedup_by(|a, b| a.path == b.path);

    let seen: HashSet<&Path> = dups
        .files
        .iter()
        .chain(&origs)
        .map(|file| file.path.as_path())
        .collect();
    let mut roots = vec![options.duplicates.to_path_buf()];
    roots.extend(options.originals.iter().cloned());
    cache.prune(&roots, |path| seen.contains(path));

    let large = |file: &&FileInfo| file.size >= options.min_size;
    let dups: Vec<&FileInfo> = dups.files.iter().filter(large).collect();
    let origs: Vec<&FileInfo> = origs.iter().filter(large).collect();
    found.duplicate_files = dups.len();
    found.original_files = origs.len();

    let dup_sizes: HashSet<u64> = dups.iter().map(|file| file.size).collect();
    let origs: Vec<&FileInfo> = origs
        .into_iter()
        .filter(|file| dup_sizes.contains(&file.size))
        .collect();
    let orig_sizes: HashSet<u64> = origs.iter().map(|file| file.size).collect();
    let dups: Vec<&FileInfo> = dups
        .into_iter()
        .filter(|file| orig_sizes.contains(&file.size))
        .collect();

    let hashes = hash_all(
        dups.iter().chain(&origs).copied(),
        cache,
        progress,
        &mut found,
    );

    let mut by_hash: HashMap<Hash, Vec<&FileInfo>> = HashMap::new();
    for file in &origs {
        if let Some(hash) = hashes.get(file.path.as_path()) {
            by_hash.entry(*hash).or_default().push(file);
        }
    }
    for dup in &dups {
        let Some(originals) = hashes.get(dup.path.as_path()).and_then(|h| by_hash.get(h)) else {
            continue;
        };
        if originals.iter().any(|original| original.same_inode(dup)) {
            found.already_linked += 1;
            continue;
        }
        found.matches.push(Match {
            duplicate: dup.path.clone(),
            original: originals[0].path.clone(),
            size_bytes: dup.size,
        });
    }
    found.warnings.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

/// The hash of each file that could be read, by path.
fn hash_all<'a>(
    files: impl Iterator<Item = &'a FileInfo>,
    cache: &mut HashCache,
    progress: &(dyn Fn(Progress) + Sync),
    found: &mut Found,
) -> HashMap<&'a Path, Hash> {
    let mut hashes = HashMap::new();
    let mut misses: Vec<&FileInfo> = Vec::new();
    for file in files {
        match cache.lookup(file) {
            Some(hash) => {
                hashes.insert(file.path.as_path(), hash);
                found.cache_hits += 1;
            }
            None => misses.push(file),
        }
    }
    let total = misses.len();
    let done = AtomicUsize::new(0);
    progress(Progress::Hashing { done: 0, total });
    for chunk in misses.chunks(CHUNK) {
        let results: Vec<_> = chunk
            .par_iter()
            .map(|file| {
                let result = hash_file(&file.path);
                let done = done.fetch_add(1, Ordering::Relaxed) + 1;
                progress(Progress::Hashing { done, total });
                (*file, result)
            })
            .collect();
        for (file, result) in results {
            match result {
                Ok(hash) => {
                    cache.insert(file, hash);
                    hashes.insert(file.path.as_path(), hash);
                    found.hashed += 1;
                }
                Err(err) => found.warnings.push(Warning {
                    path: file.path.clone(),
                    message: err.to_string(),
                }),
            }
        }
        if let Err(err) = cache.checkpoint(CHECKPOINT_INTERVAL) {
            found.cache_error.get_or_insert(err);
        }
    }
    hashes
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Mutex;

    struct Trees {
        _tmp: tempfile::TempDir,
        dups: PathBuf,
        origs: PathBuf,
    }

    fn trees() -> Trees {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let (dups, origs) = (root.join("dups"), root.join("origs"));
        fs::create_dir(&dups).unwrap();
        fs::create_dir(&origs).unwrap();
        Trees {
            _tmp: tmp,
            dups,
            origs,
        }
    }

    fn write(root: &Path, relative: &str, text: &str) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn run(t: &Trees, cache: &mut HashCache) -> Found {
        let originals = [t.origs.clone()];
        let options = FindOptions {
            duplicates: &t.dups,
            originals: &originals,
            hidden: false,
            min_size: 1,
        };
        find(&options, cache, &|_| {})
    }

    fn pairs(found: &Found, t: &Trees) -> Vec<(String, String)> {
        found
            .matches
            .iter()
            .map(|m| {
                (
                    m.duplicate
                        .strip_prefix(&t.dups)
                        .unwrap()
                        .display()
                        .to_string(),
                    m.original
                        .strip_prefix(&t.origs)
                        .unwrap()
                        .display()
                        .to_string(),
                )
            })
            .collect()
    }

    #[test]
    fn matches_by_content_whatever_the_name() {
        let t = trees();
        write(&t.origs, "2026/photo.jpg", "photo");
        write(&t.origs, "notes.txt", "notes");
        write(&t.dups, "import/IMG_1.jpg", "photo");
        write(&t.dups, "copy of notes.txt", "notes");
        write(&t.dups, "new.txt", "brand new");
        write(&t.dups, "same-size.txt", "photX");
        let found = run(&t, &mut HashCache::disabled());
        assert_eq!(
            pairs(&found, &t),
            [
                ("copy of notes.txt".into(), "notes.txt".into()),
                ("import/IMG_1.jpg".into(), "2026/photo.jpg".into()),
            ]
        );
        assert_eq!(found.matches[0].size_bytes, 5);
        assert_eq!(found.duplicate_files, 4);
        assert_eq!(found.original_files, 2);
        // new.txt has a size no original has, so it was never read.
        assert_eq!(found.hashed, 5);
        assert!(found.warnings.is_empty());
    }

    #[test]
    fn first_original_by_path_is_the_target() {
        let t = trees();
        write(&t.origs, "b/x", "same");
        write(&t.origs, "a/x", "same");
        write(&t.dups, "x", "same");
        let found = run(&t, &mut HashCache::disabled());
        assert_eq!(pairs(&found, &t), [("x".into(), "a/x".into())]);
    }

    #[test]
    fn duplicates_are_not_compared_with_each_other() {
        let t = trees();
        write(&t.dups, "a", "twin");
        write(&t.dups, "b", "twin");
        let found = run(&t, &mut HashCache::disabled());
        assert!(found.matches.is_empty());
        assert_eq!(found.hashed, 0);
    }

    #[test]
    fn small_and_hidden_files_are_left_out() {
        let t = trees();
        write(&t.origs, "empty", "");
        write(&t.dups, "empty", "");
        write(&t.origs, ".hidden", "h");
        write(&t.dups, ".hidden", "h");
        let found = run(&t, &mut HashCache::disabled());
        assert!(found.matches.is_empty());
        let originals = [t.origs.clone()];
        let options = FindOptions {
            duplicates: &t.dups,
            originals: &originals,
            hidden: true,
            min_size: 0,
        };
        let found = find(&options, &mut HashCache::disabled(), &|_| {});
        assert_eq!(found.matches.len(), 2);
    }

    #[test]
    fn hard_links_of_originals_are_counted_not_listed() {
        let t = trees();
        write(&t.origs, "a", "linked");
        fs::hard_link(t.origs.join("a"), t.dups.join("a")).unwrap();
        let found = run(&t, &mut HashCache::disabled());
        assert!(found.matches.is_empty());
        assert_eq!(found.already_linked, 1);
    }

    #[test]
    fn second_run_uses_the_cache() {
        let t = trees();
        write(&t.origs, "a", "alpha");
        write(&t.dups, "a", "alpha");
        let mut cache = HashCache::disabled();
        assert_eq!(run(&t, &mut cache).hashed, 2);
        let found = run(&t, &mut cache);
        assert_eq!((found.hashed, found.cache_hits), (0, 2));
        assert_eq!(found.matches.len(), 1);
        // A file gone from a root is dropped from the cache.
        fs::remove_file(t.dups.join("a")).unwrap();
        run(&t, &mut cache);
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn progress_counts_hashed_files() {
        let t = trees();
        write(&t.origs, "a", "alpha");
        write(&t.dups, "a", "alpha");
        let seen = Mutex::new(Vec::new());
        let originals = [t.origs.clone()];
        let options = FindOptions {
            duplicates: &t.dups,
            originals: &originals,
            hidden: false,
            min_size: 1,
        };
        find(&options, &mut HashCache::disabled(), &|p| {
            seen.lock().unwrap().push(p)
        });
        let seen = seen.into_inner().unwrap();
        assert_eq!(seen[0], Progress::Hashing { done: 0, total: 2 });
        assert_eq!(seen.last(), Some(&Progress::Hashing { done: 2, total: 2 }));
    }

    #[test]
    fn overlap_is_detected_both_ways() {
        let originals = [PathBuf::from("/data/photos"), PathBuf::from("/other")];
        assert_eq!(
            overlapping(Path::new("/data/photos/import"), &originals),
            Some(&originals[0])
        );
        assert_eq!(
            overlapping(Path::new("/data/photos"), &originals),
            Some(&originals[0])
        );
        assert_eq!(overlapping(Path::new("/"), &originals), Some(&originals[0]));
        assert_eq!(overlapping(Path::new("/data/photos2"), &originals), None);
    }
}
