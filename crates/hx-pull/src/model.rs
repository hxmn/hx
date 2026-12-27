//! What `hx pull` reports about a repository.

use std::path::PathBuf;

/// One repository and what happened to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    pub path: PathBuf,
    /// The checked-out branch, when there is one and it could be read.
    pub branch: Option<String>,
    /// The upstream configured for that branch, such as `origin/main`.
    pub upstream: Option<String>,
    pub outcome: Outcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The branch was fast-forwarded by this many commits.
    Updated { commits: u64 },
    /// Only fetched: the branch could be fast-forwarded by this many commits.
    Behind { commits: u64 },
    /// The upstream has nothing new. `ahead` commits are not on it yet.
    UpToDate { ahead: u64 },
    /// Both sides have commits of their own, so there is no fast-forward.
    Diverged { ahead: u64, behind: u64 },
    /// There is nothing to pull into, or nowhere to pull from.
    Skipped(SkipReason),
    /// Git refused. The message is git's own.
    Failed { step: PullStep, message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    /// The repository around it decides which commit it is at.
    Submodule,
    /// No working tree.
    Bare,
    NoRemote,
    DetachedHead,
    /// The checked-out branch has no commit yet.
    NoCommits,
    NoUpstream,
    /// An upstream is configured, but the remote has no such branch.
    UpstreamGone,
}

/// Where a repository failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullStep {
    /// Asking git about the repository.
    Read,
    Fetch,
    FastForward,
}

/// A directory that could not be searched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    pub path: PathBuf,
    pub message: String,
}
