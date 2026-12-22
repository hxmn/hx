//! Running git, and reading what it prints for programs.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Variables that would point git at a different repository. They are set
/// when hx is started from a git hook or alias.
const REPOSITORY_VARS: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
];

/// Runs git in `repo` and returns its stdout, or what it said when it
/// failed.
///
/// Git and ssh never ask anything: several run at once, so a question could
/// neither be told apart nor answered. Credential helpers and ssh agents
/// still work.
pub fn git(repo: &Path, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new("git");
    command
        // Keeps credential helpers from opening a window.
        .args(["-c", "credential.interactive=false", "-C"])
        .arg(repo)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "")
        // OpenSSH asks through a program that always says no, instead of on
        // the terminal.
        .env("SSH_ASKPASS", "false")
        .env("SSH_ASKPASS_REQUIRE", "force")
        .stdin(Stdio::null());
    // With a broken `.git`, git would go on to a repository further up.
    if let Some(parent) = repo.parent() {
        command.env("GIT_CEILING_DIRECTORIES", parent);
    }
    for name in REPOSITORY_VARS {
        command.env_remove(name);
    }
    let output = command.output().map_err(|err| err.to_string())?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let message = message(&String::from_utf8_lossy(&output.stderr));
    Err(if message.is_empty() {
        format!("git {} failed: {}", args[0], output.status)
    } else {
        message
    })
}

/// Git's words without the empty lines.
fn message(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
        .collect();
    lines.join("\n")
}

/// What kind of repository a directory holds.
#[derive(Debug, PartialEq, Eq)]
pub struct Kind {
    pub bare: bool,
    pub submodule: bool,
    /// Where the refs are. Worktrees of one repository share it.
    pub common_dir: PathBuf,
}

pub fn kind(repo: &Path) -> Result<Kind, String> {
    let out = git(
        repo,
        &[
            "rev-parse",
            "--is-bare-repository",
            "--git-common-dir",
            // Prints nothing, not even a line, outside a submodule.
            "--show-superproject-working-tree",
        ],
    )?;
    let mut lines = out.lines();
    let bare = lines.next() == Some("true");
    let common_dir = repo.join(lines.next().unwrap_or(".git"));
    Ok(Kind {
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

pub fn branch_status(repo: &Path) -> Result<BranchStatus, String> {
    git(
        repo,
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

fn parse_branch_status(out: &str) -> BranchStatus {
    let mut status = BranchStatus::default();
    for line in out.lines() {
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

/// Parses `+1 -2`.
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

    #[test]
    fn message_drops_empty_lines() {
        assert_eq!(message("fatal: a\n\n  b \n"), "fatal: a\n  b");
        assert_eq!(message("\n"), "");
    }
}
