//! Skipping candidates that contain git-tracked files (ADR-0004, "Git guard").

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rayon::prelude::*;

use crate::model::{Artifact, SkipReason, Skipped};

/// What git knows about a directory.
#[derive(Debug, PartialEq, Eq)]
pub enum GitStatus {
    /// No directory above it is a repository.
    NotARepository,
    /// It is in a repository, and git tracks no file in it.
    Untracked,
    /// Git tracks at least one file in it.
    Tracked,
    /// There is no git on this machine.
    GitMissing,
    /// Git could not answer; the text says why.
    Failed(String),
}

/// The nearest ancestor of `project` (itself included) that holds a `.git`
/// entry.
pub fn find_repository_root(project: &Path) -> Option<PathBuf> {
    project
        .ancestors()
        .find(|dir| dir.join(".git").symlink_metadata().is_ok())
        .map(Path::to_path_buf)
}

/// Asks git whether it tracks any file inside `project/dir_name`.
#[must_use]
pub fn read_git_status(project: &Path, dir_name: &str) -> GitStatus {
    if find_repository_root(project).is_none() {
        return GitStatus::NotARepository;
    }
    let output = Command::new("git")
        // A directory name can hold glob characters: docs/specs/SPEC-0001-git.md
        .arg("--literal-pathspecs")
        .arg("-C")
        .arg(project)
        .args(["ls-files", "-z", "--"])
        .arg(dir_name)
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

/// The artifacts, split by whether they are safe to offer.
#[derive(Debug, Default)]
pub struct GitCheck {
    /// Safe to offer.
    pub kept: Vec<Artifact>,
    /// Held back, each with the reason.
    pub skipped: Vec<Skipped>,
    /// The `git` binary could not be started, so kept artifacts inside
    /// repositories were not checked.
    pub git_missing: bool,
}

/// Splits `artifacts` into those safe to offer and those git tracks files
/// in. The input order is kept in both lists.
#[must_use]
pub fn check_git(artifacts: Vec<Artifact>) -> GitCheck {
    let statuses: Vec<(Artifact, GitStatus)> = artifacts
        .into_par_iter()
        .map(|artifact| {
            let status = read_git_status(&artifact.project, &artifact.dir_name);
            (artifact, status)
        })
        .collect();

    let mut check = GitCheck::default();
    for (artifact, status) in statuses {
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
            None => check.kept.push(artifact),
            Some(reason) => check.skipped.push(Skipped { artifact, reason }),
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

    fn artifact(project: &Path, dir_name: &str) -> Artifact {
        Artifact {
            path: project.join(dir_name),
            dir_name: dir_name.into(),
            rule: "test".into(),
            project: project.to_path_buf(),
            last_modified: None,
            size_bytes: 0,
        }
    }

    #[test]
    fn only_untracked_directories_pass_the_git_guard() {
        if !git_installed() {
            eprintln!("git not installed; skipping");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let plain = tmp.path().join("plain");
        fs::create_dir_all(plain.join("target")).unwrap();
        assert_eq!(read_git_status(&plain, "target"), GitStatus::NotARepository);

        let repo = tmp.path().join("repo");
        fs::create_dir_all(repo.join("sub/pkg/dist")).unwrap();
        fs::create_dir_all(repo.join("sub/pkg/node_modules")).unwrap();
        fs::create_dir_all(repo.join("sub/pkg/di*t")).unwrap();
        fs::write(repo.join("sub/pkg/dist/app.js"), "x").unwrap();
        fs::write(repo.join("sub/pkg/node_modules/m.js"), "x").unwrap();
        git(&repo, &["init", "-q"]);
        git(&repo, &["add", "sub/pkg/dist/app.js"]);
        let pkg = repo.join("sub/pkg");
        assert_eq!(read_git_status(&pkg, "dist"), GitStatus::Tracked);
        assert_eq!(read_git_status(&pkg, "node_modules"), GitStatus::Untracked);
        assert_eq!(read_git_status(&pkg, "di*t"), GitStatus::Untracked);
        assert_eq!(find_repository_root(&pkg), Some(repo.clone()));

        let broken = tmp.path().join("broken");
        fs::create_dir_all(broken.join("target")).unwrap();
        fs::write(broken.join(".git"), "gitdir: /nonexistent/place\n").unwrap();
        assert!(matches!(
            read_git_status(&broken, "target"),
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

        let check = check_git(vec![
            artifact(&plain, "target"),
            artifact(&repo, "node_modules"),
            artifact(&repo, "build"),
        ]);
        let kept: Vec<&str> = check.kept.iter().map(|a| a.dir_name.as_str()).collect();
        assert_eq!(kept, ["target", "node_modules"]);
        assert_eq!(check.skipped.len(), 1);
        assert_eq!(check.skipped[0].artifact.dir_name, "build");
        assert_eq!(check.skipped[0].reason, SkipReason::GitTracked);
        assert!(!check.git_missing);
    }
}
