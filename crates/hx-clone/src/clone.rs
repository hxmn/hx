//! Cloning what is not there yet (ADR-0017).

use std::path::{Path, PathBuf};
use std::{fs, io};

use hx_core::git::{PARALLEL, check_git, run_git};
use rayon::prelude::*;

use crate::list::RemoteRepository;
use crate::profile::is_plain_name;

/// How git reaches the forge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    /// HTTPS, or HTTP where the forge has nothing better.
    Https,
    /// SSH, with the keys of the user.
    Ssh,
}

/// How to clone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloneOptions {
    /// How git reaches the forge.
    pub protocol: Protocol,
    /// The host and the program, `gh` or `glab`, that has a login there. Git
    /// asks it for the password of private repositories, now and later.
    pub login: Option<(String, &'static str)>,
}

/// One repository and what happened to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    /// Its name on the forge.
    pub name: String,
    /// Where it is, or would be, on this machine.
    pub path: PathBuf,
    /// Where it is cloned from.
    pub url: String,
    /// Not everybody may read it.
    pub is_private: bool,
    /// What happened to it.
    pub outcome: Outcome,
}

/// How a clone ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// It is there now.
    Cloned,
    /// There is a repository of that name already. It was not touched.
    Skipped,
    /// It is not there.
    Failed {
        /// What git said.
        message: String,
    },
}

/// Why no repository was cloned.
#[derive(Debug, thiserror::Error)]
pub enum CloneError {
    /// The directory to clone into cannot be used.
    #[error("cannot create {}", path.display())]
    Directory {
        /// The directory.
        path: PathBuf,
        /// What the system reported.
        source: io::Error,
    },
    /// Git is missing or cannot be started.
    #[error("cannot run git")]
    Git(#[source] io::Error),
    /// The system gave no threads.
    #[error("cannot start threads")]
    Threads(#[from] rayon::ThreadPoolBuildError),
}

/// Clones every one of `repositories` into a directory of its name below
/// `dir`, which is created if it is missing, and returns them in the same
/// order. One that fails does not stop the others. `on_done` is called after
/// each one, from any thread.
///
/// # Errors
///
/// Fails when `dir` cannot be created, git cannot be started or the system
/// gives no threads. A repository that git cannot clone is an [`Outcome`], not
/// an error.
pub fn clone_all(
    repositories: &[RemoteRepository],
    dir: &Path,
    options: &CloneOptions,
    on_done: &(dyn Fn() + Sync),
) -> Result<Vec<Repository>, CloneError> {
    check_git().map_err(CloneError::Git)?;
    let dir = fs::create_dir_all(dir)
        .and_then(|()| dir.canonicalize())
        .map_err(|source| CloneError::Directory {
            path: dir.to_path_buf(),
            source,
        })?;
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(PARALLEL)
        .build()?;
    Ok(pool.install(|| {
        repositories
            .par_iter()
            .with_max_len(1)
            .map(|repo| {
                let (url, helper) = match options.protocol {
                    Protocol::Https => (&repo.https_url, helper_config(repo, options)),
                    Protocol::Ssh => (&repo.ssh_url, None),
                };
                let outcome = clone(&dir, &repo.name, url, helper.as_deref());
                on_done();
                Repository {
                    name: repo.name.clone(),
                    path: dir.join(&repo.name),
                    url: url.clone(),
                    is_private: repo.is_private,
                    outcome,
                }
            })
            .collect()
    }))
}

// Kept in the clone, so that `hx pull` works: docs/adrs/ADR-0017-clone-listing-and-safety.md
fn helper_config(repository: &RemoteRepository, options: &CloneOptions) -> Option<String> {
    let (host, program) = options.login.as_ref()?;
    repository
        .is_private
        .then(|| format!("credential.https://{host}.helper=!{program} auth git-credential"))
}

fn clone(dir: &Path, name: &str, url: &str, helper: Option<&str>) -> Outcome {
    let failed = |message: String| Outcome::Failed { message };
    // Both are the word of a server: docs/adrs/ADR-0017-clone-listing-and-safety.md
    if !is_plain_name(name) || name.eq_ignore_ascii_case(".git") {
        return failed("the name is not safe for a directory".to_string());
    }
    if !is_remote_url(url) {
        return failed("the address is neither HTTPS nor SSH".to_string());
    }
    if dir.join(name).join(".git").exists() {
        return Outcome::Skipped;
    }
    let mut args = vec!["clone", "--quiet"];
    if let Some(helper) = helper {
        args.extend(["--config", helper]);
    }
    args.extend(["--", url, name]);
    match run_git(dir, &args) {
        Ok(_) => Outcome::Cloned,
        Err(err) => failed(err.to_string()),
    }
}

fn is_remote_url(url: &str) -> bool {
    let has_scheme = ["https://", "http://", "ssh://"]
        .iter()
        .any(|scheme| url.starts_with(scheme));
    // `user@host:path`, as ssh and scp write it: docs/specs/SPEC-0001-git.md
    let is_scp_form = url
        .split_once(':')
        .is_some_and(|(login, _)| login.contains('@') && !login.contains('/'));
    has_scheme || is_scp_form
}

#[cfg(test)]
mod tests;
