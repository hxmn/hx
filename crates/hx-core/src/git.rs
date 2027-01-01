//! Running the user's git without questions (ADR-0011).

use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};

/// How many repositories commands work on at once.
// sshd drops logins beyond ten at a time by default: docs/specs/SPEC-0002-ssh.md
pub const PARALLEL: usize = 8;

// Set when hx runs from a git hook or alias: docs/specs/SPEC-0001-git.md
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

/// Why a git command gave no answer.
#[derive(Debug, thiserror::Error)]
pub enum GitError {
    /// Git could not be started.
    #[error(transparent)]
    Run(#[from] std::io::Error),
    /// Git failed and said why.
    #[error("{0}")]
    Refused(String),
    /// Git failed without a word.
    #[error("git {subcommand} failed: {status}")]
    Silent {
        /// The git command, such as `fetch`.
        subcommand: String,
        /// How git ended.
        status: ExitStatus,
    },
}

/// Checks that there is a git to run.
///
/// # Errors
///
/// Fails when git is missing or cannot be started.
pub fn check_git() -> std::io::Result<()> {
    Command::new("git")
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .map(|_| ())
}

/// Runs git in `dir` and returns its stdout. Git and ssh never ask anything.
///
/// # Errors
///
/// Fails when git cannot be started, and when it ends with a failure.
pub fn run_git(dir: &Path, args: &[&str]) -> Result<String, GitError> {
    let mut command = Command::new("git");
    command
        // No question can be answered here: docs/adrs/ADR-0011-pull-fast-forward-only.md
        .args(["-c", "credential.interactive=false", "-C"])
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "")
        .env("SSH_ASKPASS", "false")
        .env("SSH_ASKPASS_REQUIRE", "force")
        .stdin(Stdio::null());
    // Git skips a broken repository and uses the one around it: docs/specs/SPEC-0001-git.md
    if let Some(parent) = dir.parent() {
        command.env("GIT_CEILING_DIRECTORIES", parent);
    }
    for name in REPOSITORY_VARS {
        command.env_remove(name);
    }
    let output = command.output()?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let message = error_message(&String::from_utf8_lossy(&output.stderr));
    Err(if message.is_empty() {
        GitError::Silent {
            subcommand: args.first().copied().unwrap_or_default().to_string(),
            status: output.status,
        }
    } else {
        GitError::Refused(message)
    })
}

fn error_message(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
        .collect();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_drops_empty_lines() {
        assert_eq!(error_message("fatal: a\n\n  b \n"), "fatal: a\n  b");
        assert_eq!(error_message("\n"), "");
    }
}
