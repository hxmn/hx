//! Finding the repositories below a directory (ADR-0011, "Which
//! repositories").

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::model::Warning;

/// How to search.
#[derive(Debug, Default)]
pub struct ScanOptions {
    /// Also enter hidden directories.
    pub hidden: bool,
    /// Absolute, canonical paths that are never entered.
    pub exclude: Vec<PathBuf>,
}

/// What a search found.
#[derive(Debug, Default)]
pub struct Scan {
    /// The canonical roots, in the order given.
    pub roots: Vec<PathBuf>,
    /// Directories with a `.git` entry, sorted, each once.
    pub repositories: Vec<PathBuf>,
    /// Directories that could not be read.
    pub warnings: Vec<Warning>,
}

/// Why nothing was scanned.
#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    /// The root is missing or cannot be examined.
    #[error("cannot scan {}", path.display())]
    InvalidRoot {
        /// The root as it was given.
        path: PathBuf,
        /// What the system reported.
        source: std::io::Error,
    },
    /// The root is not a directory.
    #[error("cannot scan {}: not a directory", path.display())]
    NotADirectory {
        /// The root as it was given.
        path: PathBuf,
    },
}

const NEVER_ENTER: &[&str] = &[
    ".git",
    ".hg",
    ".jj",
    ".svn",
    "node_modules",
    "site-packages",
];

/// Finds the repositories in `roots`. The search does not go on inside a
/// repository it found, except when that is one of the roots. Symlinks are
/// not followed.
///
/// # Errors
///
/// Fails when a root does not exist or is not a directory.
pub fn scan(roots: &[PathBuf], options: &ScanOptions) -> Result<Scan, ScanError> {
    let mut found = Scan::default();
    for root in roots {
        let path = fs::canonicalize(root).map_err(|source| ScanError::InvalidRoot {
            path: root.clone(),
            source,
        })?;
        if !path.is_dir() {
            return Err(ScanError::NotADirectory { path: root.clone() });
        }
        found.roots.push(path);
    }

    let mut repos = BTreeSet::new();
    for root in &found.roots {
        if is_repository(root) {
            repos.insert(root.clone());
        }
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            for subdir in list_subdirs(&dir, options, &mut found.warnings) {
                if is_repository(&subdir) {
                    repos.insert(subdir);
                } else {
                    stack.push(subdir);
                }
            }
        }
    }
    found.repositories = repos.into_iter().collect();
    found.warnings.sort_by(|a, b| a.path.cmp(&b.path));
    found.warnings.dedup();
    Ok(found)
}

fn is_repository(dir: &Path) -> bool {
    dir.join(".git").symlink_metadata().is_ok()
}

fn list_subdirs(dir: &Path, options: &ScanOptions, warnings: &mut Vec<Warning>) -> Vec<PathBuf> {
    let mut warn = |err: std::io::Error| {
        warnings.push(Warning {
            path: dir.to_path_buf(),
            message: err.to_string(),
        });
    };
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => {
            warn(err);
            return Vec::new();
        }
    };
    let mut subdirs = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => {
                warn(err);
                continue;
            }
        };
        // Does not follow symlinks: docs/adrs/ADR-0011-pull-fast-forward-only.md
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let name = entry.file_name();
        let hidden = name.as_encoded_bytes().starts_with(b".");
        if (hidden && !options.hidden) || NEVER_ENTER.iter().any(|never| name == *never) {
            continue;
        }
        let path = entry.path();
        if !options.exclude.contains(&path) {
            subdirs.push(path);
        }
    }
    subdirs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_dirs(root: &Path, dirs: &[&str]) {
        for dir in dirs {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
    }

    fn found(base: &Path, roots: &[&str], options: &ScanOptions) -> Vec<String> {
        let roots: Vec<PathBuf> = roots.iter().map(|root| base.join(root)).collect();
        let base = fs::canonicalize(base).unwrap();
        scan(&roots, options)
            .unwrap()
            .repositories
            .iter()
            .map(|path| path.strip_prefix(&base).unwrap().display().to_string())
            .collect()
    }

    #[test]
    fn finds_repositories_and_stops_at_them() {
        let tmp = tempfile::tempdir().unwrap();
        create_dirs(
            tmp.path(),
            &[
                "b/.git",
                "b/nested/.git",
                "group/a/.git",
                "plain/src",
                "app/node_modules/m/.git",
                ".cache/c/.git",
            ],
        );
        fs::create_dir(tmp.path().join("worktree")).unwrap();
        fs::write(tmp.path().join("worktree/.git"), "gitdir: x\n").unwrap();

        let opts = ScanOptions::default();
        assert_eq!(
            found(tmp.path(), &[""], &opts),
            ["b", "group/a", "worktree"]
        );
        let opts = ScanOptions {
            hidden: true,
            ..ScanOptions::default()
        };
        assert_eq!(
            found(tmp.path(), &[""], &opts),
            [".cache/c", "b", "group/a", "worktree"]
        );
    }

    #[test]
    fn searches_inside_a_root_that_is_a_repository() {
        let tmp = tempfile::tempdir().unwrap();
        create_dirs(tmp.path(), &["meta/.git", "meta/clones/a/.git"]);
        let opts = ScanOptions::default();
        assert_eq!(
            found(tmp.path(), &["meta"], &opts),
            ["meta", "meta/clones/a"]
        );
        assert_eq!(
            found(tmp.path(), &["", "meta", "meta/clones"], &opts),
            ["meta", "meta/clones/a"]
        );
    }

    #[test]
    fn leaves_out_excluded_directories_and_symlinks() {
        let tmp = tempfile::tempdir().unwrap();
        create_dirs(tmp.path(), &["Library/x/.git", "real/a/.git"]);
        std::os::unix::fs::symlink(tmp.path().join("real/a"), tmp.path().join("link")).unwrap();
        let opts = ScanOptions {
            exclude: vec![fs::canonicalize(tmp.path().join("Library")).unwrap()],
            ..ScanOptions::default()
        };
        assert_eq!(found(tmp.path(), &[""], &opts), ["real/a"]);
    }

    #[test]
    fn a_bad_root_is_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let missing = scan(&[tmp.path().join("missing")], &ScanOptions::default());
        assert!(matches!(missing, Err(ScanError::InvalidRoot { .. })));
        let file = tmp.path().join("file");
        fs::write(&file, "x").unwrap();
        let not_dir = scan(&[file], &ScanOptions::default());
        assert!(matches!(not_dir, Err(ScanError::NotADirectory { .. })));
    }
}
