use std::path::{Path, PathBuf};

use hx_core::git::{GitError, run_git};

/// What kind of repository a directory holds.
#[derive(Debug, PartialEq, Eq)]
pub struct RepositoryKind {
    pub bare: bool,
    pub submodule: bool,
    /// Where the refs are. Worktrees of one repository share it.
    pub common_dir: PathBuf,
}

pub fn read_kind(repository: &Path) -> Result<RepositoryKind, GitError> {
    let out = run_git(
        repository,
        &[
            "rev-parse",
            "--is-bare-repository",
            "--git-common-dir",
            "--show-superproject-working-tree",
        ],
    )?;
    let mut lines = out.lines();
    let bare = lines.next() == Some("true");
    let common_dir = repository.join(lines.next().unwrap_or(".git"));
    Ok(RepositoryKind {
        bare,
        submodule: lines.next().is_some(),
        common_dir: common_dir.canonicalize().unwrap_or(common_dir),
    })
}

/// The checked-out branch compared with its upstream.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct BranchStatus {
    /// `None` with a detached HEAD.
    pub branch: Option<String>,
    /// The branch has a commit.
    pub has_commits: bool,
    pub upstream: Option<String>,
    /// Commits ahead of and behind the upstream; `None` when the upstream
    /// does not exist.
    pub ahead_behind: Option<(u64, u64)>,
}

pub fn read_branch_status(repository: &Path) -> Result<BranchStatus, GitError> {
    run_git(
        repository,
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v2",
            "--branch",
            "--ahead-behind",
            "--untracked-files=no",
            "--ignore-submodules=all",
        ],
    )
    .map(|out| parse_branch_status(&out))
}

fn parse_branch_status(text: &str) -> BranchStatus {
    let mut status = BranchStatus::default();
    for line in text.lines() {
        let Some((key, value)) = line
            .strip_prefix("# branch.")
            .and_then(|header| header.split_once(' '))
        else {
            continue;
        };
        match key {
            "oid" => status.has_commits = value != "(initial)",
            "head" if value != "(detached)" => status.branch = Some(value.to_string()),
            "upstream" => status.upstream = Some(value.to_string()),
            "ab" => status.ahead_behind = parse_ahead_behind(value),
            _ => {}
        }
    }
    status
}

fn parse_ahead_behind(value: &str) -> Option<(u64, u64)> {
    let (ahead, behind) = value.split_once(' ')?;
    Some((
        ahead.strip_prefix('+')?.parse().ok()?,
        behind.strip_prefix('-')?.parse().ok()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_branch_with_upstream() {
        let out = "# branch.oid 1234\n# branch.head main\n# branch.upstream origin/main\n\
                   # branch.ab +2 -3\n1 .M N... 100644 100644 100644 a b file\n";
        assert_eq!(
            parse_branch_status(out),
            BranchStatus {
                branch: Some("main".into()),
                has_commits: true,
                upstream: Some("origin/main".into()),
                ahead_behind: Some((2, 3)),
            }
        );
    }

    #[test]
    fn parses_what_is_missing() {
        let gone = "# branch.oid 1234\n# branch.head x\n# branch.upstream origin/x\n";
        assert_eq!(parse_branch_status(gone).ahead_behind, None);
        let detached = "# branch.oid 1234\n# branch.head (detached)\n";
        assert_eq!(parse_branch_status(detached).branch, None);
        let unborn = "# branch.oid (initial)\n# branch.head main\n";
        assert!(!parse_branch_status(unborn).has_commits);
    }
}
