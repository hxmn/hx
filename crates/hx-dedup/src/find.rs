//! Finding the files whose content exists below an originals directory
//! (ADR-0008), or a second time below the same directory (ADR-0020).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use rayon::prelude::*;

use crate::cache::{CacheError, HashCache};
use crate::hash::{Hash, hash_file};
use crate::model::{Dirs, Match, ScannedFile, Warning};
use crate::single::find_in_dir;
use crate::walk::walk;

const SAVE_INTERVAL: Duration = Duration::from_secs(30);

const BATCH_SIZE: usize = 256;

/// What to compare.
#[derive(Debug, Clone, Copy)]
pub struct FindOptions<'a> {
    /// Canonical directories. Separate ones must not overlap (see
    /// [`overlapping_dir`]).
    pub dirs: &'a Dirs,
    /// Also look at hidden files and inside hidden directories.
    pub hidden: bool,
    /// Smaller files are left out on both sides.
    pub min_size: u64,
}

/// Progress of the slow part, for a progress display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// The walks are done; this many files need to be read.
    Hashing {
        /// Files read so far.
        done: usize,
        /// Files to read in all.
        total: usize,
    },
}

/// The duplicates, and how they were found.
#[derive(Debug, Default)]
pub struct Found {
    /// Sorted by duplicate path.
    pub matches: Vec<Match>,
    /// What could not be read, from walks and hashing, sorted by path.
    pub warnings: Vec<Warning>,
    /// Files of at least the minimum size below the duplicates directory, or
    /// below the single directory.
    pub duplicate_files: usize,
    /// The same below the originals directories. Equal to `duplicate_files`
    /// for a single directory.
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
#[must_use]
pub fn overlapping_dir<'a>(duplicates: &Path, originals: &'a [PathBuf]) -> Option<&'a PathBuf> {
    originals
        .iter()
        .find(|original| duplicates.starts_with(original) || original.starts_with(duplicates))
}

/// Finds the duplicates and their originals. Hashes come from and go to
/// `cache`; entries of files no longer found below the roots are dropped from
/// it. The caller saves the cache at the end.
pub fn find_matches(
    options: &FindOptions,
    cache: &mut HashCache,
    progress: &(dyn Fn(Progress) + Sync),
) -> Found {
    match options.dirs {
        Dirs::Single(dir) => find_in_dir(dir, options, cache, progress),
        Dirs::Separate {
            duplicates,
            originals,
        } => find_across(duplicates, originals, options, cache, progress),
    }
}

fn find_across(
    duplicates_dir: &Path,
    originals_dirs: &[PathBuf],
    options: &FindOptions,
    cache: &mut HashCache,
    progress: &(dyn Fn(Progress) + Sync),
) -> Found {
    let mut found = Found::default();
    let duplicates = walk(duplicates_dir, options.hidden);
    found.warnings.extend(duplicates.warnings);
    let mut originals: Vec<ScannedFile> = Vec::new();
    for root in originals_dirs {
        let walked = walk(root, options.hidden);
        originals.extend(walked.files);
        found.warnings.extend(walked.warnings);
    }
    originals.sort_by(|a, b| a.path.cmp(&b.path));
    originals.dedup_by(|a, b| a.path == b.path);

    let seen: HashSet<&Path> = duplicates
        .files
        .iter()
        .chain(&originals)
        .map(|file| file.path.as_path())
        .collect();
    let mut roots = vec![duplicates_dir.to_path_buf()];
    roots.extend(originals_dirs.iter().cloned());
    cache.prune(&roots, |path| seen.contains(path));

    let large = |file: &&ScannedFile| file.size >= options.min_size;
    let duplicates: Vec<&ScannedFile> = duplicates.files.iter().filter(large).collect();
    let originals: Vec<&ScannedFile> = originals.iter().filter(large).collect();
    found.duplicate_files = duplicates.len();
    found.original_files = originals.len();

    let duplicate_sizes: HashSet<u64> = duplicates.iter().map(|file| file.size).collect();
    let originals: Vec<&ScannedFile> = originals
        .into_iter()
        .filter(|file| duplicate_sizes.contains(&file.size))
        .collect();
    let original_sizes: HashSet<u64> = originals.iter().map(|file| file.size).collect();
    let duplicates: Vec<&ScannedFile> = duplicates
        .into_iter()
        .filter(|file| original_sizes.contains(&file.size))
        .collect();

    let hashes = hash_all(
        duplicates.iter().chain(&originals).copied(),
        cache,
        progress,
        &mut found,
    );

    let mut by_hash: HashMap<Hash, Vec<&ScannedFile>> = HashMap::new();
    for file in &originals {
        if let Some(hash) = hashes.get(file.path.as_path()) {
            by_hash.entry(*hash).or_default().push(file);
        }
    }
    for duplicate in &duplicates {
        let Some(originals) = hashes
            .get(duplicate.path.as_path())
            .and_then(|h| by_hash.get(h))
        else {
            continue;
        };
        let Some(original) = originals.first() else {
            continue;
        };
        if originals
            .iter()
            .any(|original| original.is_same_file(duplicate))
        {
            found.already_linked += 1;
            continue;
        }
        found.matches.push(Match {
            duplicate: duplicate.path.clone(),
            original: original.path.clone(),
            size_bytes: duplicate.size,
        });
    }
    found.warnings.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

pub(crate) fn hash_all<'a>(
    files: impl Iterator<Item = &'a ScannedFile>,
    cache: &mut HashCache,
    progress: &(dyn Fn(Progress) + Sync),
    found: &mut Found,
) -> HashMap<&'a Path, Hash> {
    let mut hashes = HashMap::new();
    let mut misses: Vec<&ScannedFile> = Vec::new();
    for file in files {
        match cache.cached_hash(file) {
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
    for chunk in misses.chunks(BATCH_SIZE) {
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
        if let Err(err) = cache.save_if_due(SAVE_INTERVAL) {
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
        _temp_dir: tempfile::TempDir,
        duplicates: PathBuf,
        originals: PathBuf,
    }

    fn trees() -> Trees {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let (duplicates, originals) = (root.join("duplicates"), root.join("originals"));
        fs::create_dir(&duplicates).unwrap();
        fs::create_dir(&originals).unwrap();
        Trees {
            _temp_dir: tmp,
            duplicates,
            originals,
        }
    }

    fn write(root: &Path, relative: &str, text: &str) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn dirs(trees: &Trees) -> Dirs {
        Dirs::Separate {
            duplicates: trees.duplicates.clone(),
            originals: vec![trees.originals.clone()],
        }
    }

    fn run(trees: &Trees, cache: &mut HashCache) -> Found {
        let options = FindOptions {
            dirs: &dirs(trees),
            hidden: false,
            min_size: 1,
        };
        find_matches(&options, cache, &|_| {})
    }

    fn pairs(found: &Found, trees: &Trees) -> Vec<(String, String)> {
        found
            .matches
            .iter()
            .map(|m| {
                (
                    m.duplicate
                        .strip_prefix(&trees.duplicates)
                        .unwrap()
                        .display()
                        .to_string(),
                    m.original
                        .strip_prefix(&trees.originals)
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
        write(&t.originals, "2026/photo.jpg", "photo");
        write(&t.originals, "notes.txt", "notes");
        write(&t.duplicates, "import/IMG_1.jpg", "photo");
        write(&t.duplicates, "copy of notes.txt", "notes");
        write(&t.duplicates, "new.txt", "brand new");
        write(&t.duplicates, "same-size.txt", "photX");
        let found = run(&t, &mut HashCache::new());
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
        assert_eq!(found.hashed, 5);
        assert_eq!(found.warnings, []);
    }

    #[test]
    fn the_first_original_by_path_is_the_target() {
        let t = trees();
        write(&t.originals, "b/x", "same");
        write(&t.originals, "a/x", "same");
        write(&t.duplicates, "x", "same");
        let found = run(&t, &mut HashCache::new());
        assert_eq!(pairs(&found, &t), [("x".into(), "a/x".into())]);
    }

    #[test]
    fn duplicates_are_not_compared_with_each_other() {
        let t = trees();
        write(&t.duplicates, "a", "twin");
        write(&t.duplicates, "b", "twin");
        let found = run(&t, &mut HashCache::new());
        assert_eq!(found.matches, []);
        assert_eq!(found.hashed, 0);
    }

    #[test]
    fn small_and_hidden_files_are_left_out() {
        let t = trees();
        write(&t.originals, "empty", "");
        write(&t.duplicates, "empty", "");
        write(&t.originals, ".hidden", "h");
        write(&t.duplicates, ".hidden", "h");
        let found = run(&t, &mut HashCache::new());
        assert_eq!(found.matches, []);
        let options = FindOptions {
            dirs: &dirs(&t),
            hidden: true,
            min_size: 0,
        };
        let found = find_matches(&options, &mut HashCache::new(), &|_| {});
        assert_eq!(found.matches.len(), 2);
    }

    #[test]
    fn hard_links_of_originals_are_counted_not_listed() {
        let t = trees();
        write(&t.originals, "a", "linked");
        fs::hard_link(t.originals.join("a"), t.duplicates.join("a")).unwrap();
        let found = run(&t, &mut HashCache::new());
        assert_eq!(found.matches, []);
        assert_eq!(found.already_linked, 1);
    }

    #[test]
    fn second_run_uses_the_cache() {
        let t = trees();
        write(&t.originals, "a", "alpha");
        write(&t.duplicates, "a", "alpha");
        let mut cache = HashCache::new();
        assert_eq!(run(&t, &mut cache).hashed, 2);
        let found = run(&t, &mut cache);
        assert_eq!((found.hashed, found.cache_hits), (0, 2));
        assert_eq!(found.matches.len(), 1);
        fs::remove_file(t.duplicates.join("a")).unwrap();
        run(&t, &mut cache);
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn progress_counts_hashed_files() {
        let t = trees();
        write(&t.originals, "a", "alpha");
        write(&t.duplicates, "a", "alpha");
        let seen = Mutex::new(Vec::new());
        let options = FindOptions {
            dirs: &dirs(&t),
            hidden: false,
            min_size: 1,
        };
        find_matches(&options, &mut HashCache::new(), &|p| {
            seen.lock().unwrap().push(p);
        });
        let seen = seen.into_inner().unwrap();
        assert_eq!(seen[0], Progress::Hashing { done: 0, total: 2 });
        assert_eq!(seen.last(), Some(&Progress::Hashing { done: 2, total: 2 }));
    }

    #[test]
    fn overlap_is_detected_both_ways() {
        let originals = [PathBuf::from("/data/photos"), PathBuf::from("/other")];
        assert_eq!(
            overlapping_dir(Path::new("/data/photos/import"), &originals),
            Some(&originals[0])
        );
        assert_eq!(
            overlapping_dir(Path::new("/data/photos"), &originals),
            Some(&originals[0])
        );
        assert_eq!(
            overlapping_dir(Path::new("/"), &originals),
            Some(&originals[0])
        );
        assert_eq!(
            overlapping_dir(Path::new("/data/photos2"), &originals),
            None
        );
    }
}
