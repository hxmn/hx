//! What `hx pull` reports about a repository.

use std::path::PathBuf;

/// One repository and what happened to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    /// Its canonical path.
    pub path: PathBuf,
    /// The checked-out branch, when there is one and it could be read.
    pub branch: Option<String>,
    /// The upstream configured for that branch, such as `origin/main`.
    pub upstream: Option<String>,
    /// What happened to it.
    pub outcome: Outcome,
}

/// How a pull ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The branch was fast-forwarded by this many commits.
    Updated {
        /// How many commits it moved.
        commits: u64,
    },
    /// Only fetched: the branch could be fast-forwarded by this many commits.
    Behind {
        /// How many commits it is behind.
        commits: u64,
    },
    /// The upstream has nothing new. `ahead` commits are not on it yet.
    UpToDate {
        /// Commits that only this machine has.
        ahead: u64,
    },
    /// Both sides have commits of their own, so there is no fast-forward.
    Diverged {
        /// Commits that only this machine has.
        ahead: u64,
        /// Commits that only the upstream has.
        behind: u64,
    },
    /// There is nothing to pull into, or nowhere to pull from.
    Skipped(SkipReason),
    /// Git refused. The message is git's own.
    Failed {
        /// What hx was doing.
        step: PullStep,
        /// What git said.
        message: String,
    },
}

/// Why a repository was left as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    /// The repository around it decides which commit it is at.
    Submodule,
    /// No working tree.
    Bare,
    /// There is nothing to fetch from.
    NoRemote,
    /// No branch is checked out.
    DetachedHead,
    /// The checked-out branch has no commit yet.
    NoCommits,
    /// The branch follows no other one.
    NoUpstream,
    /// An upstream is configured, but the remote has no such branch.
    UpstreamGone,
}

/// Where a repository failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullStep {
    /// Asking git about the repository.
    Read,
    /// Getting the new commits.
    Fetch,
    /// Moving the branch.
    FastForward,
}

/// A directory that could not be searched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    /// The directory.
    pub path: PathBuf,
    /// Why it could not be read.
    pub message: String,
}
