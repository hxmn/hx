//! Fetching repositories and fast-forwarding their branches (ADR-0011).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rayon::prelude::*;

use crate::git::{self, git};
use crate::model::{Outcome, Repo, SkipReason, Step};

/// How many repositories are worked on at once. Many repositories tend to
/// be on one server, and sshd by default drops logins beyond ten at a time.
pub const PARALLEL: usize = 8;

#[derive(Debug, Default, Clone, Copy)]
pub struct PullOptions {
    /// Fetch, and leave the branches where they are.
    pub fetch_only: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum PullError {
    #[error("cannot run git: {0}")]
    Git(std::io::Error),
    #[error("cannot start threads: {0}")]
    Threads(#[from] rayon::ThreadPoolBuildError),
}

/// Pulls every repository in `paths` and returns them in the same order. A
/// repository that fails does not stop the others. `on_done` is called after
/// each one, from any thread.
pub fn pull_all(
    paths: &[PathBuf],
    opts: PullOptions,
    on_done: &(dyn Fn() + Sync),
) -> Result<Vec<Repo>, PullError> {
    Command::new("git")
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .map_err(PullError::Git)?;
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(PARALLEL)
        .build()?;
    Ok(pool.install(|| {
        let kinds: Vec<_> = paths.par_iter().map(|path| git::kind(path)).collect();

        // Worktrees of one repository share its refs. Fetching them at the
        // same time would fail on git's locks, so they take turns.
        let mut groups: BTreeMap<PathBuf, Vec<usize>> = BTreeMap::new();
        for (index, kind) in kinds.iter().enumerate() {
            let key = match kind {
                Ok(kind) => kind.common_dir.clone(),
                Err(_) => paths[index].clone(),
            };
            groups.entry(key).or_default().push(index);
        }

        let mut repos: Vec<(usize, Repo)> = groups
            .into_values()
            .collect::<Vec<_>>()
            .into_par_iter()
            // One group at a time per thread: few are slow, most are not.
            .with_max_len(1)
            .flat_map_iter(|indices| {
                let kinds = &kinds;
                indices.into_iter().map(move |index| {
                    let repo = pull(&paths[index], &kinds[index], opts);
                    on_done();
                    (index, repo)
                })
            })
            .collect();
        repos.sort_by_key(|(index, _)| *index);
        repos.into_iter().map(|(_, repo)| repo).collect()
    }))
}

fn pull(path: &Path, kind: &Result<git::Kind, String>, opts: PullOptions) -> Repo {
    let mut repo = Repo {
        path: path.to_path_buf(),
        branch: None,
        upstream: None,
        outcome: Outcome::UpToDate { ahead: 0 },
    };
    repo.outcome = match kind {
        Err(message) => Outcome::Failed {
            step: Step::Read,
            message: message.clone(),
        },
        Ok(kind) if kind.submodule => Outcome::Skipped(SkipReason::Submodule),
        Ok(kind) if kind.bare => Outcome::Skipped(SkipReason::Bare),
        Ok(_) => fetch_and_forward(&mut repo, opts)
            .unwrap_or_else(|(step, message)| Outcome::Failed { step, message }),
    };
    repo
}

/// Fills in the branch and upstream of `repo` as soon as they are known.
fn fetch_and_forward(repo: &mut Repo, opts: PullOptions) -> Result<Outcome, (Step, String)> {
    let path = repo.path.clone();
    let remotes = git(&path, &["remote"]).map_err(|message| (Step::Read, message))?;
    if !remotes.is_empty() {
        // Without a name, git takes the remote of the current branch, else
        // `origin`.
        git(&path, &["fetch", "--quiet"]).map_err(|message| (Step::Fetch, message))?;
    }

    let status = git::branch_status(&path).map_err(|message| (Step::Read, message))?;
    repo.branch = status.branch;
    repo.upstream = status.upstream;
    let skipped = |reason| Ok(Outcome::Skipped(reason));
    if remotes.is_empty() {
        return skipped(SkipReason::NoRemote);
    }
    if repo.branch.is_none() {
        return skipped(SkipReason::DetachedHead);
    }
    if !status.has_commits {
        return skipped(SkipReason::NoCommits);
    }
    if repo.upstream.is_none() {
        return skipped(SkipReason::NoUpstream);
    }
    match status.ahead_behind {
        None => skipped(SkipReason::UpstreamGone),
        Some((ahead, 0)) => Ok(Outcome::UpToDate { ahead }),
        Some((0, commits)) if opts.fetch_only => Ok(Outcome::Behind { commits }),
        Some((0, commits)) => {
            // Git itself refuses, before touching anything, when a file that
            // changed upstream has local changes. An autostash would instead
            // leave conflicts behind.
            git(
                &path,
                &[
                    "merge",
                    "--ff-only",
                    "--no-autostash",
                    "--quiet",
                    "@{upstream}",
                ],
            )
            .map_err(|message| (Step::FastForward, message))?;
            Ok(Outcome::Updated { commits })
        }
        Some((ahead, behind)) => Ok(Outcome::Diverged { ahead, behind }),
    }
}

#[cfg(test)]
mod tests;
