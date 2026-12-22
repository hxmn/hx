//! The `--json` report of `hx pull` (schema version 1).

use std::path::Path;

use hx_pull::{Discovery, Outcome, Repo, SkipReason, Step};
use serde::Serialize;

/// Every value of `status` and `reason`, for the test that they are
/// documented.
#[cfg(test)]
pub const NAMES: &[&str] = &[
    "updated",
    "behind",
    "up_to_date",
    "diverged",
    "skipped",
    "failed",
    "submodule",
    "bare",
    "no_remote",
    "detached_head",
    "no_commits",
    "no_upstream",
    "upstream_gone",
    "read",
    "fetch",
    "fast_forward",
];

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema_version: u32,
    pub fetch_only: bool,
    pub roots: Vec<String>,
    pub repositories: Vec<RepoEntry>,
    pub warnings: Vec<WarningEntry>,
    pub summary: Summary,
}

#[derive(Debug, Serialize)]
pub struct RepoEntry {
    pub path: String,
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub status: &'static str,
    pub ahead: Option<u64>,
    pub behind: Option<u64>,
    pub reason: Option<&'static str>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct WarningEntry {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub found: usize,
    pub updated: usize,
    pub behind: usize,
    pub up_to_date: usize,
    pub diverged: usize,
    pub skipped: usize,
    pub failed: usize,
}

impl Summary {
    pub fn new(repos: &[Repo]) -> Self {
        let mut summary = Self {
            found: repos.len(),
            ..Self::default()
        };
        for repo in repos {
            *match repo.outcome {
                Outcome::Updated { .. } => &mut summary.updated,
                Outcome::Behind { .. } => &mut summary.behind,
                Outcome::UpToDate { .. } => &mut summary.up_to_date,
                Outcome::Diverged { .. } => &mut summary.diverged,
                Outcome::Skipped(_) => &mut summary.skipped,
                Outcome::Failed { .. } => &mut summary.failed,
            } += 1;
        }
        summary
    }
}

impl Report {
    pub fn new(fetch_only: bool, discovery: &Discovery, repos: &[Repo], summary: Summary) -> Self {
        Self {
            schema_version: 1,
            fetch_only,
            roots: discovery.roots.iter().map(|root| text(root)).collect(),
            repositories: repos.iter().map(entry).collect(),
            warnings: discovery
                .warnings
                .iter()
                .map(|warning| WarningEntry {
                    path: text(&warning.path),
                    message: warning.message.clone(),
                })
                .collect(),
            summary,
        }
    }
}

/// The word for an outcome, in the table and in the report.
pub fn status(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::Updated { .. } => "updated",
        Outcome::Behind { .. } => "behind",
        Outcome::UpToDate { .. } => "up_to_date",
        Outcome::Diverged { .. } => "diverged",
        Outcome::Skipped(_) => "skipped",
        Outcome::Failed { .. } => "failed",
    }
}

fn entry(repo: &Repo) -> RepoEntry {
    let (ahead, behind) = match repo.outcome {
        Outcome::Updated { commits } | Outcome::Behind { commits } => (Some(0), Some(commits)),
        Outcome::UpToDate { ahead } => (Some(ahead), Some(0)),
        Outcome::Diverged { ahead, behind } => (Some(ahead), Some(behind)),
        Outcome::Skipped(_) | Outcome::Failed { .. } => (None, None),
    };
    let (reason, error) = match &repo.outcome {
        Outcome::Skipped(reason) => (Some(skip_reason(*reason)), None),
        Outcome::Failed { step, message } => (Some(step_name(*step)), Some(message.clone())),
        _ => (None, None),
    };
    RepoEntry {
        path: text(&repo.path),
        branch: repo.branch.clone(),
        upstream: repo.upstream.clone(),
        status: status(&repo.outcome),
        ahead,
        behind,
        reason,
        error,
    }
}

fn skip_reason(reason: SkipReason) -> &'static str {
    match reason {
        SkipReason::Submodule => "submodule",
        SkipReason::Bare => "bare",
        SkipReason::NoRemote => "no_remote",
        SkipReason::DetachedHead => "detached_head",
        SkipReason::NoCommits => "no_commits",
        SkipReason::NoUpstream => "no_upstream",
        SkipReason::UpstreamGone => "upstream_gone",
    }
}

fn step_name(step: Step) -> &'static str {
    match step {
        Step::Read => "read",
        Step::Fetch => "fetch",
        Step::FastForward => "fast_forward",
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
