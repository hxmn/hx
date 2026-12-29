//! The hash cache (ADR-0008).

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::hash::Hash;
use crate::model::ScannedFile;

/// The cache file's name inside the hx cache directory.
pub const CACHE_FILE_NAME: &str = "dedup-hashes.json";

const VERSION: u32 = 1;

/// Why the cache could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum CacheError {
    /// The file exists but cannot be read.
    #[error("cannot read {}", path.display())]
    Read {
        /// The cache file.
        path: PathBuf,
        /// What the system reported.
        source: io::Error,
    },
    /// The file is not in the cache's format.
    #[error("{} is not a valid cache file", path.display())]
    Parse {
        /// The cache file.
        path: PathBuf,
        /// Where and what the mistake is.
        source: serde_json::Error,
    },
    /// Another version of hx wrote the file.
    #[error("{} has the unknown cache version {version}", path.display())]
    UnknownVersion {
        /// The cache file.
        path: PathBuf,
        /// The format version it names.
        version: u32,
    },
    /// The file could not be saved.
    #[error("cannot write {}", path.display())]
    Write {
        /// The cache file.
        path: PathBuf,
        /// What the system reported.
        source: io::Error,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CachedHash {
    size: u64,
    #[serde(rename = "mtime_ns")]
    modified_nanos: u64,
    inode: u64,
    #[serde(rename = "blake3")]
    hash: String,
}

#[derive(Serialize, Deserialize)]
struct CacheFile {
    version: u32,
    files: BTreeMap<String, CachedHash>,
}

/// Hashes of files, valid while size, modification time and inode stay.
#[derive(Debug)]
pub struct HashCache {
    path: Option<PathBuf>,
    files: BTreeMap<String, CachedHash>,
    dirty: bool,
    last_save: Instant,
}

impl Default for HashCache {
    fn default() -> Self {
        Self::new()
    }
}

impl HashCache {
    /// A cache that remembers within one run and is never saved.
    #[must_use]
    pub fn new() -> Self {
        Self::with_path(None)
    }

    fn with_path(path: Option<PathBuf>) -> Self {
        Self {
            path,
            files: BTreeMap::new(),
            dirty: false,
            last_save: Instant::now(),
        }
    }

    /// Loads the cache at `path`. A missing file is an empty cache. A file
    /// that cannot be read or understood also gives an empty cache, which
    /// replaces it on save, and the error says why.
    #[must_use]
    pub fn load(path: PathBuf) -> (Self, Option<CacheError>) {
        let (files, problem) = match read_files(&path) {
            Ok(files) => (files, None),
            Err(problem) => (BTreeMap::new(), Some(problem)),
        };
        let mut cache = Self::with_path(Some(path));
        cache.files = files;
        (cache, problem)
    }

    /// Where the cache is saved; `None` when it is not.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// How many files the cache knows.
    #[must_use]
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Whether the cache knows no file.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The cached hash of `file`, if the file has not changed since.
    #[must_use]
    pub fn cached_hash(&self, file: &ScannedFile) -> Option<Hash> {
        let entry = self.files.get(file.path.to_str()?)?;
        let unchanged = entry.size == file.size
            && Some(entry.modified_nanos) == file.modified_nanos
            && entry.inode == file.inode;
        if !unchanged {
            return None;
        }
        Hash::from_hex(&entry.hash).ok()
    }

    /// Remembers the hash of `file`. Files whose path is not UTF-8 or whose
    /// modification time is unknown are not cached.
    pub fn insert(&mut self, file: &ScannedFile, hash: Hash) {
        let (Some(key), Some(modified_nanos)) = (file.path.to_str(), file.modified_nanos) else {
            return;
        };
        let entry = CachedHash {
            size: file.size,
            modified_nanos,
            inode: file.inode,
            hash: hash.to_hex().to_string(),
        };
        if self.files.get(key) != Some(&entry) {
            self.files.insert(key.to_string(), entry);
            self.dirty = true;
        }
    }

    /// Drops the entries below one of `roots` whose path `seen` rejects:
    /// files that a complete walk of those roots did not find.
    pub fn prune(&mut self, roots: &[PathBuf], seen: impl Fn(&Path) -> bool) {
        let before = self.files.len();
        self.files.retain(|key, _| {
            let path = Path::new(key);
            !roots.iter().any(|root| path.starts_with(root)) || seen(path)
        });
        self.dirty |= self.files.len() != before;
    }

    /// Saves when something changed and the last save is at least
    /// `interval` ago.
    ///
    /// # Errors
    ///
    /// Fails when [`HashCache::save`] does.
    pub fn save_if_due(&mut self, interval: Duration) -> Result<(), CacheError> {
        if self.last_save.elapsed() >= interval {
            self.save()
        } else {
            Ok(())
        }
    }

    /// Writes the cache, if it has a path and something changed. Readers never
    /// see half of it.
    ///
    /// # Errors
    ///
    /// Fails when the file or its directory cannot be written. The old file
    /// then stays as it was.
    pub fn save(&mut self) -> Result<(), CacheError> {
        let Some(path) = self.path.clone() else {
            return Ok(());
        };
        if !self.dirty {
            return Ok(());
        }
        let error = |source: io::Error| CacheError::Write {
            path: path.clone(),
            source,
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(error)?;
        }
        let stored = CacheFile {
            version: VERSION,
            files: std::mem::take(&mut self.files),
        };
        let bytes = serde_json::to_vec(&stored);
        self.files = stored.files;
        let bytes = bytes.map_err(|err| error(io::Error::other(err)))?;
        let mut tmp = path.clone().into_os_string();
        tmp.push(format!(".{}.tmp", std::process::id()));
        let tmp = PathBuf::from(tmp);
        fs::write(&tmp, bytes)
            .and_then(|()| fs::rename(&tmp, &path))
            .map_err(|err| {
                let _ = fs::remove_file(&tmp);
                error(err)
            })?;
        self.dirty = false;
        self.last_save = Instant::now();
        Ok(())
    }
}

fn read_files(path: &Path) -> Result<BTreeMap<String, CachedHash>, CacheError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(source) => {
            return Err(CacheError::Read {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    let stored: CacheFile = serde_json::from_slice(&bytes).map_err(|source| CacheError::Parse {
        path: path.to_path_buf(),
        source,
    })?;
    if stored.version != VERSION {
        return Err(CacheError::UnknownVersion {
            path: path.to_path_buf(),
            version: stored.version,
        });
    }
    Ok(stored.files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scanned_file(path: &str, size: u64, modified_nanos: u64, inode: u64) -> ScannedFile {
        ScannedFile {
            path: PathBuf::from(path),
            size,
            modified_nanos: Some(modified_nanos),
            device: 1,
            inode,
        }
    }

    #[test]
    fn lookup_needs_an_unchanged_file() {
        let mut cache = HashCache::new();
        let file = scanned_file("/o/a", 10, 1000, 7);
        let hash = blake3::hash(b"a");
        assert_eq!(cache.cached_hash(&file), None);
        cache.insert(&file, hash);
        assert_eq!(cache.cached_hash(&file), Some(hash));
        assert_eq!(cache.cached_hash(&scanned_file("/o/a", 11, 1000, 7)), None);
        assert_eq!(cache.cached_hash(&scanned_file("/o/a", 10, 1001, 7)), None);
        assert_eq!(cache.cached_hash(&scanned_file("/o/a", 10, 1000, 8)), None);
        assert_eq!(cache.cached_hash(&scanned_file("/o/b", 10, 1000, 7)), None);
    }

    #[test]
    fn files_without_time_are_not_cached() {
        let mut cache = HashCache::new();
        let mut file = scanned_file("/o/a", 10, 0, 7);
        file.modified_nanos = None;
        cache.insert(&file, blake3::hash(b"a"));
        assert!(cache.is_empty());
        assert_eq!(cache.cached_hash(&file), None);
    }

    #[test]
    fn a_saved_cache_loads_unchanged() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("hx").join(CACHE_FILE_NAME);
        let (mut cache, problem) = HashCache::load(path.clone());
        assert!(problem.is_none());
        assert!(cache.is_empty());
        let file = scanned_file("/o/a", 10, 1000, 7);
        cache.insert(&file, blake3::hash(b"a"));
        cache.save().unwrap();
        let (loaded, problem) = HashCache::load(path.clone());
        assert!(problem.is_none());
        assert_eq!(loaded.path(), Some(path.as_path()));
        assert_eq!(loaded.cached_hash(&file), Some(blake3::hash(b"a")));
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        let text = fs::read_to_string(&path).unwrap();
        let expected = format!(
            r#"{{"version":1,"files":{{"/o/a":{{"size":10,"mtime_ns":1000,"inode":7,"blake3":"{}"}}}}}}"#,
            blake3::hash(b"a")
        );
        assert_eq!(text, expected);
    }

    #[test]
    fn unchanged_cache_is_not_written() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(CACHE_FILE_NAME);
        let (mut cache, _) = HashCache::load(path.clone());
        cache.save().unwrap();
        assert!(!path.exists());
        let file = scanned_file("/o/a", 10, 1000, 7);
        cache.insert(&file, blake3::hash(b"a"));
        cache.save().unwrap();
        fs::remove_file(&path).unwrap();
        cache.insert(&file, blake3::hash(b"a"));
        cache.save().unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn a_due_save_waits_for_the_interval() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(CACHE_FILE_NAME);
        let (mut cache, _) = HashCache::load(path.clone());
        cache.insert(&scanned_file("/o/a", 10, 1000, 7), blake3::hash(b"a"));
        cache.save_if_due(Duration::from_secs(3600)).unwrap();
        assert!(!path.exists());
        cache.save_if_due(Duration::ZERO).unwrap();
        assert!(path.exists());
    }

    #[test]
    fn broken_or_foreign_files_give_an_empty_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(CACHE_FILE_NAME);
        fs::write(&path, "not json").unwrap();
        let (cache, problem) = HashCache::load(path.clone());
        assert!(cache.is_empty());
        assert!(
            matches!(problem, Some(CacheError::Parse { .. })),
            "{problem:?}"
        );
        fs::write(&path, r#"{"version":2,"files":{}}"#).unwrap();
        let (mut cache, problem) = HashCache::load(path.clone());
        assert!(
            matches!(problem, Some(CacheError::UnknownVersion { version: 2, .. })),
            "{problem:?}"
        );
        cache.insert(&scanned_file("/o/a", 1, 1, 1), blake3::hash(b"a"));
        cache.save().unwrap();
        assert!(HashCache::load(path).1.is_none());
    }

    #[test]
    fn unwritable_location_is_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let blocker = tmp.path().join("file");
        fs::write(&blocker, "x").unwrap();
        let (mut cache, _) = HashCache::load(blocker.join(CACHE_FILE_NAME));
        cache.insert(&scanned_file("/o/a", 1, 1, 1), blake3::hash(b"a"));
        assert!(cache.save().is_err());
    }

    #[test]
    fn prune_drops_unseen_files_below_the_roots_only() {
        let mut cache = HashCache::new();
        for path in ["/o/kept", "/o/gone", "/other/x", "/original/y"] {
            cache.insert(&scanned_file(path, 1, 1, 1), blake3::hash(path.as_bytes()));
        }
        cache.prune(&[PathBuf::from("/o")], |path| path == Path::new("/o/kept"));
        let keys: Vec<&str> = cache.files.keys().map(String::as_str).collect();
        assert_eq!(keys, ["/o/kept", "/original/y", "/other/x"]);
    }
}
