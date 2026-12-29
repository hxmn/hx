//! Listing the regular files below a directory.

use std::fs;
use std::path::{Path, PathBuf};

use crate::model::{ScannedFile, Warning};

/// What a walk found.
#[derive(Debug, Default)]
pub struct Walk {
    /// Regular files, sorted by path.
    pub files: Vec<ScannedFile>,
    /// Directories and entries that could not be read.
    pub warnings: Vec<Warning>,
}

/// Lists every regular file below `root`. Symlinks are neither followed nor
/// listed; nor are sockets, FIFOs and devices. Entries whose name starts
/// with a dot, and everything below them, are skipped unless `hidden`.
#[must_use]
pub fn walk(root: &Path, hidden: bool) -> Walk {
    let mut found = Walk::default();
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) => {
                found.warnings.push(warning(&dir, &err));
                continue;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(err) => {
                    found.warnings.push(warning(&dir, &err));
                    continue;
                }
            };
            let path = entry.path();
            if !hidden && is_hidden(&path) {
                continue;
            }
            // Does not follow symlinks: docs/adrs/ADR-0008-dedup-matching-cache-and-replacement.md
            let meta = match entry.metadata() {
                Ok(meta) => meta,
                Err(err) => {
                    found.warnings.push(warning(&path, &err));
                    continue;
                }
            };
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                found.files.push(ScannedFile::new(path, &meta));
            }
        }
    }
    found.files.sort_by(|a, b| a.path.cmp(&b.path));
    found.warnings.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.as_encoded_bytes().starts_with(b"."))
}

fn warning(path: &Path, error: &std::io::Error) -> Warning {
    Warning {
        path: path.to_path_buf(),
        message: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, relative: &str, text: &str) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn names(found: &Walk, root: &Path) -> Vec<String> {
        found
            .files
            .iter()
            .map(|f| f.path.strip_prefix(root).unwrap().display().to_string())
            .collect()
    }

    #[test]
    fn lists_regular_files_sorted() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write(root, "b.txt", "bb");
        write(root, "a/z.txt", "z");
        write(root, "a/deep/y.txt", "yyy");
        fs::create_dir(root.join("empty")).unwrap();
        let found = walk(root, false);
        assert_eq!(names(&found, root), ["a/deep/y.txt", "a/z.txt", "b.txt"]);
        assert_eq!(found.files[0].size, 3);
        assert_eq!(found.warnings, []);
    }

    #[test]
    fn hidden_entries_need_the_flag() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write(root, ".hidden", "h");
        write(root, ".git/objects/x", "x");
        write(root, "seen", "s");
        assert_eq!(names(&walk(root, false), root), ["seen"]);
        assert_eq!(
            names(&walk(root, true), root),
            [".git/objects/x", ".hidden", "seen"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_not_followed_or_listed() {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        write(outside.path(), "secret", "s");
        let root = tmp.path();
        write(root, "real", "r");
        std::os::unix::fs::symlink(outside.path(), root.join("dir-link")).unwrap();
        std::os::unix::fs::symlink(root.join("real"), root.join("file-link")).unwrap();
        assert_eq!(names(&walk(root, false), root), ["real"]);
    }

    #[test]
    fn missing_root_is_a_warning() {
        let tmp = tempfile::tempdir().unwrap();
        let found = walk(&tmp.path().join("missing"), false);
        assert_eq!(found.files, []);
        assert_eq!(found.warnings.len(), 1);
    }
}
