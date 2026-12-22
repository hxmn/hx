//! Finding the repositories below a directory (ADR-0011, "Which
//! repositories").

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::model::Warning;

#[derive(Debug, Default)]
pub struct ScanOptions {
    /// Also enter hidden directories.
    pub hidden: bool,
    /// Absolute, canonical paths that are never entered.
    pub exclude: Vec<PathBuf>,
}

#[derive(Debug, Default)]
pub struct Discovery {
    /// The canonical roots, in the order given.
    pub roots: Vec<PathBuf>,
    /// Directories with a `.git` entry, sorted, each once.
    pub repos: Vec<PathBuf>,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    #[error("cannot scan {}: {source}", path.display())]
    InvalidRoot {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("cannot scan {}: not a directory", path.display())]
    NotADirectory { path: PathBuf },
}

/// Never entered: version-control data and installed packages.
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
pub fn discover(roots: &[PathBuf], opts: &ScanOptions) -> Result<Discovery, ScanError> {
    let mut found = Discovery::default();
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
        if is_repo(root) {
            repos.insert(root.clone());
        }
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            for subdir in subdirs(&dir, opts, &mut found.warnings) {
                if is_repo(&subdir) {
                    repos.insert(subdir);
                } else {
                    stack.push(subdir);
                }
            }
        }
    }
    found.repos = repos.into_iter().collect();
    found.warnings.sort_by(|a, b| a.path.cmp(&b.path));
    // Roots inside each other meet the same directory twice.
    found.warnings.dedup();
    Ok(found)
}

/// A `.git` directory, or the `.git` file of a worktree or submodule.
fn is_repo(dir: &Path) -> bool {
    dir.join(".git").symlink_metadata().is_ok()
}

/// The directories in `dir` that the search enters.
fn subdirs(dir: &Path, opts: &ScanOptions, warnings: &mut Vec<Warning>) -> Vec<PathBuf> {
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
        // `file_type` does not follow symlinks.
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let name = entry.file_name();
        let hidden = name.as_encoded_bytes().starts_with(b".");
        if (hidden && !opts.hidden) || NEVER_ENTER.iter().any(|never| name == *never) {
            continue;
        }
        let path = entry.path();
        if !opts.exclude.contains(&path) {
            subdirs.push(path);
        }
    }
    subdirs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mkdirs(root: &Path, dirs: &[&str]) {
        for dir in dirs {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
    }

    /// Paths of the repositories found, relative to `base`.
    fn found(base: &Path, roots: &[&str], opts: &ScanOptions) -> Vec<String> {
        let roots: Vec<PathBuf> = roots.iter().map(|root| base.join(root)).collect();
        let base = fs::canonicalize(base).unwrap();
        discover(&roots, opts)
            .unwrap()
            .repos
            .iter()
            .map(|path| path.strip_prefix(&base).unwrap().display().to_string())
            .collect()
    }

    #[test]
    fn finds_repositories_and_stops_at_them() {
        let tmp = tempfile::tempdir().unwrap();
        mkdirs(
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
        mkdirs(tmp.path(), &["meta/.git", "meta/clones/a/.git"]);
        let opts = ScanOptions::default();
        assert_eq!(
            found(tmp.path(), &["meta"], &opts),
            ["meta", "meta/clones/a"]
        );
        // The same repository reached from two roots is listed once.
        assert_eq!(
            found(tmp.path(), &["", "meta", "meta/clones"], &opts),
            ["meta", "meta/clones/a"]
        );
    }

    #[test]
    fn leaves_out_excluded_directories_and_symlinks() {
        let tmp = tempfile::tempdir().unwrap();
        mkdirs(tmp.path(), &["Library/x/.git", "real/a/.git"]);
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
        let missing = discover(&[tmp.path().join("missing")], &ScanOptions::default());
        assert!(matches!(missing, Err(ScanError::InvalidRoot { .. })));
        let file = tmp.path().join("file");
        fs::write(&file, "x").unwrap();
        let not_dir = discover(&[file], &ScanOptions::default());
        assert!(matches!(not_dir, Err(ScanError::NotADirectory { .. })));
    }
}
