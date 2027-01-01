//! Skipping candidates that contain git-tracked files (ADR-0004, "Git guard").

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rayon::prelude::*;

use crate::model::{SkipReason, Skipped};

/// What git knows about a file or directory.
#[derive(Debug, PartialEq, Eq)]
pub enum GitStatus {
    /// No directory above it is a repository.
    NotARepository,
    /// It is in a repository, and git tracks neither it nor a file in it.
    Untracked,
    /// Git tracks it, or at least one file in it.
    Tracked,
    /// There is no git on this machine.
    GitMissing,
    /// Git could not answer; the text says why.
    Failed(String),
}

/// The nearest ancestor of `dir` (itself included) that holds a `.git`
/// entry.
pub fn find_repository_root(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .find(|dir| dir.join(".git").symlink_metadata().is_ok())
        .map(Path::to_path_buf)
}

/// Asks git whether it tracks `path`, or any file inside it.
#[must_use]
pub fn read_git_status(path: &Path) -> GitStatus {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return GitStatus::Failed("the path has no name".to_string());
    };
    if find_repository_root(parent).is_none() {
        return GitStatus::NotARepository;
    }
    let output = Command::new("git")
        // A name can hold glob characters: docs/specs/SPEC-0001-git.md
        .arg("--literal-pathspecs")
        .arg("-C")
        .arg(parent)
        .args(["ls-files", "-z", "--"])
        .arg(name)
        // Set when hx runs from a git hook or alias: docs/specs/SPEC-0001-git.md
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdin(Stdio::null())
        .output();
    match output {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => GitStatus::GitMissing,
        Err(err) => GitStatus::Failed(err.to_string()),
        Ok(out) if !out.status.success() => {
            GitStatus::Failed(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
        Ok(out) if out.stdout.is_empty() => GitStatus::Untracked,
        Ok(_) => GitStatus::Tracked,
    }
}

/// The candidates, split by whether they are safe to offer.
#[derive(Debug)]
pub struct GitCheck<T> {
    /// Safe to offer.
    pub kept: Vec<T>,
    /// Held back, each with the reason.
    pub skipped: Vec<Skipped>,
    /// The `git` binary could not be started, so kept candidates inside
    /// repositories were not checked.
    pub git_missing: bool,
}

/// Splits `candidates` into those safe to offer and those git tracks, or
/// tracks files in. `path` says where a candidate is. The input order is kept
/// in both lists.
#[must_use]
pub fn check_git<T: Send>(candidates: Vec<T>, path: impl Fn(&T) -> &Path + Sync) -> GitCheck<T> {
    let statuses: Vec<(T, GitStatus)> = candidates
        .into_par_iter()
        .map(|candidate| {
            let status = read_git_status(path(&candidate));
            (candidate, status)
        })
        .collect();

    let mut check = GitCheck {
        kept: Vec::new(),
        skipped: Vec::new(),
        git_missing: false,
    };
    for (candidate, status) in statuses {
        let reason = match status {
            GitStatus::NotARepository | GitStatus::Untracked => None,
            GitStatus::GitMissing => {
                check.git_missing = true;
                None
            }
            GitStatus::Tracked => Some(SkipReason::GitTracked),
            GitStatus::Failed(detail) => Some(SkipReason::GitCheckFailed(detail)),
        };
        match reason {
            None => check.kept.push(candidate),
            Some(reason) => check.skipped.push(Skipped {
                path: path(&candidate).to_path_buf(),
                reason,
            }),
        }
    }
    check
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn git_installed() -> bool {
        Command::new("git").arg("--version").output().is_ok()
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?} failed");
    }

    #[test]
    fn only_untracked_paths_pass_the_git_guard() {
        if !git_installed() {
            eprintln!("git not installed; skipping");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let plain = tmp.path().join("plain");
        fs::create_dir_all(plain.join("target")).unwrap();
        assert_eq!(
            read_git_status(&plain.join("target")),
            GitStatus::NotARepository
        );

        let repo = tmp.path().join("repo");
        fs::create_dir_all(repo.join("sub/pkg/dist")).unwrap();
        fs::create_dir_all(repo.join("sub/pkg/node_modules")).unwrap();
        fs::create_dir_all(repo.join("sub/pkg/di*t")).unwrap();
        fs::write(repo.join("sub/pkg/dist/app.js"), "x").unwrap();
        fs::write(repo.join("sub/pkg/node_modules/m.js"), "x").unwrap();
        git(&repo, &["init", "-q"]);
        git(&repo, &["add", "sub/pkg/dist/app.js"]);
        let pkg = repo.join("sub/pkg");
        assert_eq!(read_git_status(&pkg.join("dist")), GitStatus::Tracked);
        assert_eq!(
            read_git_status(&pkg.join("dist/app.js")),
            GitStatus::Tracked
        );
        assert_eq!(
            read_git_status(&pkg.join("node_modules")),
            GitStatus::Untracked
        );
        assert_eq!(read_git_status(&pkg.join("di*t")), GitStatus::Untracked);
        assert_eq!(find_repository_root(&pkg), Some(repo.clone()));

        let broken = tmp.path().join("broken");
        fs::create_dir_all(broken.join("target")).unwrap();
        fs::write(broken.join(".git"), "gitdir: /nonexistent/place\n").unwrap();
        assert!(matches!(
            read_git_status(&broken.join("target")),
            GitStatus::Failed(_)
        ));
    }

    #[test]
    fn check_git_splits_tracked_from_untracked() {
        if !git_installed() {
            eprintln!("git not installed; skipping");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let plain = tmp.path().join("plain");
        fs::create_dir_all(plain.join("target")).unwrap();
        let repo = tmp.path().join("repo");
        fs::create_dir_all(repo.join("node_modules")).unwrap();
        fs::create_dir_all(repo.join("build")).unwrap();
        fs::write(repo.join("node_modules/m.js"), "x").unwrap();
        fs::write(repo.join("build/out.txt"), "x").unwrap();
        git(&repo, &["init", "-q"]);
        git(&repo, &["add", "build/out.txt"]);

        let paths = [
            plain.join("target"),
            repo.join("node_modules"),
            repo.join("build"),
        ];
        let check = check_git(paths.to_vec(), |path| path);
        assert_eq!(check.kept, paths[..2]);
        assert_eq!(check.skipped.len(), 1);
        assert_eq!(check.skipped[0].path, paths[2]);
        assert_eq!(check.skipped[0].reason, SkipReason::GitTracked);
        assert!(!check.git_missing);
    }
}
