//! What is below a source directory.

use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::model::{Kind, Warning};

/// A file or symlink that a scan found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Where it is.
    pub path: PathBuf,
    /// The path relative to the scanned directory.
    pub relative: PathBuf,
    /// What it is; never a directory.
    pub kind: Kind,
    /// Length of a file; 0 for a symlink.
    pub size_bytes: u64,
    /// The time of the last modification.
    pub modified: Option<SystemTime>,
}

impl Entry {
    /// Takes what a plan needs from `metadata`. `None` if that belongs to
    /// something that is neither a file nor a symlink.
    #[must_use]
    pub fn new(path: PathBuf, relative: PathBuf, metadata: &Metadata) -> Option<Self> {
        let (kind, size_bytes) = if metadata.is_file() {
            (Kind::File, metadata.len())
        } else if metadata.is_symlink() {
            (Kind::Symlink, 0)
        } else {
            return None;
        };
        Some(Self {
            path,
            relative,
            kind,
            size_bytes,
            modified: metadata.modified().ok(),
        })
    }
}

/// What to leave out.
#[derive(Debug, Clone, Default)]
pub struct ScanOptions {
    /// Leave out names that start with a dot.
    pub skip_hidden: bool,
    /// Leave out symlinks.
    pub skip_symlinks: bool,
    /// Leave out this directory, given relative to the scanned one.
    pub excluded: Option<PathBuf>,
}

/// What a scan found.
#[derive(Debug, Default)]
pub struct Scan {
    /// Files and symlinks, sorted by path.
    pub entries: Vec<Entry>,
    /// Directories relative to the scanned one, which is the first.
    pub dirs: Vec<PathBuf>,
    /// How many hidden files and directories were left out.
    pub hidden: usize,
    /// How many symlinks were left out.
    pub symlinks: usize,
    /// What could not be read, and what is neither file, directory nor
    /// symlink.
    pub warnings: Vec<Warning>,
}

/// Lists everything below `root`. Symlinks are not followed.
#[must_use]
pub fn scan_dir(root: &Path, options: &ScanOptions) -> Scan {
    let mut scan = Scan::default();
    let mut stack = vec![PathBuf::new()];
    while let Some(dir) = stack.pop() {
        let path = root.join(&dir);
        let found = fs::read_dir(&path).and_then(Iterator::collect::<io::Result<Vec<_>>>);
        match found {
            Ok(found) => {
                for entry in found {
                    scan.add(&entry, dir.join(entry.file_name()), options, &mut stack);
                }
            }
            Err(err) => scan.warn(path, err.to_string()),
        }
        scan.dirs.push(dir);
    }
    scan.entries.sort_by(|a, b| a.path.cmp(&b.path));
    scan.dirs.sort();
    scan.warnings.sort_by(|a, b| a.path.cmp(&b.path));
    scan
}

impl Scan {
    fn add(
        &mut self,
        entry: &fs::DirEntry,
        relative: PathBuf,
        options: &ScanOptions,
        stack: &mut Vec<PathBuf>,
    ) {
        if options.excluded.as_ref() == Some(&relative) {
            return;
        }
        let name = entry.file_name();
        if options.skip_hidden && name.as_encoded_bytes().starts_with(b".") {
            self.hidden += 1;
            return;
        }
        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(err) => return self.warn(entry.path(), err.to_string()),
        };
        if metadata.is_dir() {
            stack.push(relative);
        } else if metadata.is_symlink() && options.skip_symlinks {
            self.symlinks += 1;
        } else if let Some(entry) = Entry::new(entry.path(), relative, &metadata) {
            self.entries.push(entry);
        } else {
            self.warn(entry.path(), "not a file, directory or symlink".to_string());
        }
    }

    fn warn(&mut self, path: PathBuf, message: String) {
        self.warnings.push(Warning { path, message });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::os::unix::net::UnixListener;

    fn tree() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for dir in ["a/deep", ".git", "empty"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        for file in ["b.txt", "a/deep/c.txt", ".git/config", ".env"] {
            fs::write(root.join(file), "abc").unwrap();
        }
        symlink("nowhere", root.join("link")).unwrap();
        tmp
    }

    fn names(scan: &Scan) -> Vec<&str> {
        let paths = scan.entries.iter().map(|entry| &entry.relative);
        paths.map(|path| path.to_str().unwrap()).collect()
    }

    #[test]
    fn everything_is_found() {
        let tmp = tree();
        let scan = scan_dir(tmp.path(), &ScanOptions::default());
        assert_eq!(
            names(&scan),
            [".env", ".git/config", "a/deep/c.txt", "b.txt", "link"]
        );
        assert_eq!(scan.entries[4].kind, Kind::Symlink);
        assert_eq!(scan.entries[3].size_bytes, 3);
        let dirs = ["", ".git", "a", "a/deep", "empty"].map(PathBuf::from);
        assert_eq!(scan.dirs, dirs);
        assert_eq!(scan.warnings, []);
    }

    #[test]
    fn what_is_left_out_is_counted() {
        let tmp = tree();
        let options = ScanOptions {
            skip_hidden: true,
            skip_symlinks: true,
            excluded: Some("a/deep".into()),
        };
        let scan = scan_dir(tmp.path(), &options);
        assert_eq!(names(&scan), ["b.txt"]);
        assert_eq!((scan.hidden, scan.symlinks), (2, 1));
    }

    #[test]
    fn what_cannot_be_handled_is_a_warning() {
        let tmp = tempfile::tempdir().unwrap();
        let _socket = UnixListener::bind(tmp.path().join("socket")).unwrap();
        let scan = scan_dir(tmp.path(), &ScanOptions::default());
        assert_eq!(scan.warnings.len(), 1);
        let scan = scan_dir(&tmp.path().join("missing"), &ScanOptions::default());
        assert_eq!(scan.warnings.len(), 1);
    }
}
