//! Fetching repositories and fast-forwarding their branches (ADR-0011).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rayon::prelude::*;

use crate::git::{self, GitError, run_git};
use crate::model::{Outcome, PullStep, Repository, SkipReason};

/// How many repositories are worked on at once.
// sshd drops logins beyond ten at a time by default: docs/specs/SPEC-0002-ssh.md
pub const PARALLEL: usize = 8;

/// How far to go.
#[derive(Debug, Default, Clone, Copy)]
pub struct PullOptions {
    /// Fetch, and leave the branches where they are.
    pub fetch_only: bool,
}

/// Why no repository was pulled.
#[derive(Debug, thiserror::Error)]
pub enum PullError {
    /// Git is missing or cannot be started.
    #[error("cannot run git")]
    Git(#[source] std::io::Error),
    /// The system gave no threads.
    #[error("cannot start threads")]
    Threads(#[from] rayon::ThreadPoolBuildError),
}

/// Pulls every repository in `paths` and returns them in the same order. A
/// repository that fails does not stop the others. `on_done` is called after
/// each one, from any thread.
///
/// # Errors
///
/// Fails when git cannot be started or the system gives no threads. A
/// repository that git refuses to pull is an [`Outcome`], not an error.
pub fn pull_all(
    paths: &[PathBuf],
    options: PullOptions,
    on_done: &(dyn Fn() + Sync),
) -> Result<Vec<Repository>, PullError> {
    Command::new("git")
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .map_err(PullError::Git)?;
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(PARALLEL)
        .build()?;
    Ok(pool.install(|| {
        let kinds: Vec<_> = paths
            .par_iter()
            .enumerate()
            .map(|(index, path)| (index, path, git::read_kind(path)))
            .collect();

        // Worktrees share refs, and git's locks fail at once: docs/adrs/ADR-0011-pull-fast-forward-only.md
        let mut groups: BTreeMap<PathBuf, Vec<_>> = BTreeMap::new();
        for (index, path, kind) in kinds {
            let key = match &kind {
                Ok(kind) => kind.common_dir.clone(),
                Err(_) => path.clone(),
            };
            groups.entry(key).or_default().push((index, path, kind));
        }

        let mut repos: Vec<(usize, Repository)> = groups
            .into_values()
            .collect::<Vec<_>>()
            .into_par_iter()
            .with_max_len(1)
            .flat_map_iter(|group| {
                group.into_iter().map(|(index, path, kind)| {
                    let repo = pull(path, &kind, options);
                    on_done();
                    (index, repo)
                })
            })
            .collect();
        repos.sort_by_key(|(index, _)| *index);
        repos.into_iter().map(|(_, repo)| repo).collect()
    }))
}

struct StepError {
    step: PullStep,
    source: GitError,
}

fn failed_at(step: PullStep) -> impl Fn(GitError) -> StepError {
    move |source| StepError { step, source }
}

fn pull(
    path: &Path,
    kind: &Result<git::RepositoryKind, GitError>,
    options: PullOptions,
) -> Repository {
    let mut repo = Repository {
        path: path.to_path_buf(),
        branch: None,
        upstream: None,
        outcome: Outcome::UpToDate { ahead: 0 },
    };
    repo.outcome = match kind {
        Err(err) => Outcome::Failed {
            step: PullStep::Read,
            message: err.to_string(),
        },
        Ok(kind) if kind.submodule => Outcome::Skipped(SkipReason::Submodule),
        Ok(kind) if kind.bare => Outcome::Skipped(SkipReason::Bare),
        Ok(_) => fetch_and_forward(&mut repo, options).unwrap_or_else(|err| Outcome::Failed {
            step: err.step,
            message: err.source.to_string(),
        }),
    };
    repo
}

fn fetch_and_forward(
    repository: &mut Repository,
    options: PullOptions,
) -> Result<Outcome, StepError> {
    let path = repository.path.clone();
    let remotes = run_git(&path, &["remote"]).map_err(failed_at(PullStep::Read))?;
    if !remotes.is_empty() {
        run_git(&path, &["fetch", "--quiet"]).map_err(failed_at(PullStep::Fetch))?;
    }

    let status = git::read_branch_status(&path).map_err(failed_at(PullStep::Read))?;
    repository.branch = status.branch;
    repository.upstream = status.upstream;
    let skipped = |reason| Ok(Outcome::Skipped(reason));
    if remotes.is_empty() {
        return skipped(SkipReason::NoRemote);
    }
    if repository.branch.is_none() {
        return skipped(SkipReason::DetachedHead);
    }
    if !status.has_commits {
        return skipped(SkipReason::NoCommits);
    }
    if repository.upstream.is_none() {
        return skipped(SkipReason::NoUpstream);
    }
    match status.ahead_behind {
        None => skipped(SkipReason::UpstreamGone),
        Some((ahead, 0)) => Ok(Outcome::UpToDate { ahead }),
        Some((0, commits)) if options.fetch_only => Ok(Outcome::Behind { commits }),
        Some((0, commits)) => {
            // An autostash can leave conflicts: docs/adrs/ADR-0011-pull-fast-forward-only.md
            run_git(
                &path,
                &[
                    "merge",
                    "--ff-only",
                    "--no-autostash",
                    "--quiet",
                    "@{upstream}",
                ],
            )
            .map_err(failed_at(PullStep::FastForward))?;
            Ok(Outcome::Updated { commits })
        }
        Some((ahead, behind)) => Ok(Outcome::Diverged { ahead, behind }),
    }
}

#[cfg(test)]
mod tests;
