use std::path::Path;

use hx_pull::{Outcome, PullStep, Repository, Scan, SkipReason};
use serde::Serialize;

/// Every value of `status` and `reason`.
#[cfg(test)]
pub const DOCUMENTED_NAMES: &[&str] = &[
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
    pub repositories: Vec<RepositoryEntry>,
    pub warnings: Vec<WarningEntry>,
    pub summary: Summary,
}

#[derive(Debug, Serialize)]
pub struct RepositoryEntry {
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
    pub fn new(repositories: &[Repository]) -> Self {
        let mut summary = Self {
            found: repositories.len(),
            ..Self::default()
        };
        for repo in repositories {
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
    pub fn new(
        fetch_only: bool,
        scan: &Scan,
        repositories: &[Repository],
        summary: Summary,
    ) -> Self {
        Self {
            schema_version: 1,
            fetch_only,
            roots: scan.roots.iter().map(|root| path_text(root)).collect(),
            repositories: repositories.iter().map(repository_entry).collect(),
            warnings: scan
                .warnings
                .iter()
                .map(|warning| WarningEntry {
                    path: path_text(&warning.path),
                    message: warning.message.clone(),
                })
                .collect(),
            summary,
        }
    }
}

/// The word for an outcome, in the table and in the report.
pub fn status_name(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::Updated { .. } => "updated",
        Outcome::Behind { .. } => "behind",
        Outcome::UpToDate { .. } => "up_to_date",
        Outcome::Diverged { .. } => "diverged",
        Outcome::Skipped(_) => "skipped",
        Outcome::Failed { .. } => "failed",
    }
}

fn repository_entry(repository: &Repository) -> RepositoryEntry {
    let (ahead, behind) = match repository.outcome {
        Outcome::Updated { commits } | Outcome::Behind { commits } => (Some(0), Some(commits)),
        Outcome::UpToDate { ahead } => (Some(ahead), Some(0)),
        Outcome::Diverged { ahead, behind } => (Some(ahead), Some(behind)),
        Outcome::Skipped(_) | Outcome::Failed { .. } => (None, None),
    };
    let (reason, error) = match &repository.outcome {
        Outcome::Skipped(reason) => (Some(reason_name(*reason)), None),
        Outcome::Failed { step, message } => (Some(step_name(*step)), Some(message.clone())),
        _ => (None, None),
    };
    RepositoryEntry {
        path: path_text(&repository.path),
        branch: repository.branch.clone(),
        upstream: repository.upstream.clone(),
        status: status_name(&repository.outcome),
        ahead,
        behind,
        reason,
        error,
    }
}

fn reason_name(reason: SkipReason) -> &'static str {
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

fn step_name(step: PullStep) -> &'static str {
    match step {
        PullStep::Read => "read",
        PullStep::Fetch => "fetch",
        PullStep::FastForward => "fast_forward",
    }
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
