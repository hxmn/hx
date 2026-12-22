use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

fn git_installed() -> bool {
    Command::new("git").arg("--version").output().is_ok()
}

/// A directory with a repository `origin` and clones of it.
struct Fixture {
    tmp: tempfile::TempDir,
}

impl Fixture {
    /// `None` when git is not installed.
    fn new() -> Option<Self> {
        if !git_installed() {
            eprintln!("git not installed; skipping");
            return None;
        }
        let fixture = Self {
            tmp: tempfile::tempdir().unwrap(),
        };
        fs::create_dir(fixture.path("origin")).unwrap();
        fixture.run("origin", &["init", "-q", "-b", "main"]);
        fixture.commit("origin", "file", "one\n");
        Some(fixture)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.tmp.path().canonicalize().unwrap().join(name)
    }

    fn run(&self, dir: &str, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(["-c", "protocol.file.allow=always"])
            .arg("-C")
            .arg(self.path(dir))
            .args(args)
            // Not the developer's own configuration.
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    fn commit(&self, dir: &str, file: &str, text: &str) {
        fs::write(self.path(dir).join(file), text).unwrap();
        self.run(dir, &["add", file]);
        self.run(dir, &["commit", "-q", "-m", "x"]);
    }

    fn clone(&self, name: &str) {
        self.run("", &["clone", "-q", "origin", name]);
    }

    fn head(&self, dir: &str) -> String {
        self.run(dir, &["rev-parse", "HEAD"])
    }

    fn pull_with(&self, names: &[&str], fetch_only: bool) -> Vec<Repo> {
        let paths: Vec<PathBuf> = names.iter().map(|name| self.path(name)).collect();
        pull_all(&paths, PullOptions { fetch_only }, &|| {}).unwrap()
    }

    fn pull(&self, name: &str) -> Repo {
        self.pull_with(&[name], false).remove(0)
    }
}

#[test]
fn fast_forwards_the_current_branch() {
    let Some(f) = Fixture::new() else { return };
    f.clone("a");
    f.commit("origin", "file", "two\n");
    f.commit("origin", "file", "three\n");

    let fetched = f.pull_with(&["a"], true).remove(0);
    assert_eq!(fetched.outcome, Outcome::Behind { commits: 2 });
    assert_eq!(fetched.branch.as_deref(), Some("main"));
    assert_eq!(fetched.upstream.as_deref(), Some("origin/main"));
    assert_ne!(f.head("a"), f.head("origin"));

    assert_eq!(f.pull("a").outcome, Outcome::Updated { commits: 2 });
    assert_eq!(f.head("a"), f.head("origin"));
    assert_eq!(f.pull("a").outcome, Outcome::UpToDate { ahead: 0 });
}

#[test]
fn leaves_local_commits_alone() {
    let Some(f) = Fixture::new() else { return };
    f.clone("a");
    f.commit("a", "mine", "x\n");
    let head = f.head("a");
    assert_eq!(f.pull("a").outcome, Outcome::UpToDate { ahead: 1 });

    f.commit("origin", "file", "two\n");
    let diverged = Outcome::Diverged {
        ahead: 1,
        behind: 1,
    };
    assert_eq!(f.pull("a").outcome, diverged);
    assert_eq!(f.head("a"), head);
}

#[test]
fn keeps_uncommitted_changes() {
    let Some(f) = Fixture::new() else { return };
    f.commit("origin", "other", "one\n");
    f.clone("a");
    // Even when the repository asks for a stash.
    f.run("a", &["config", "merge.autoStash", "true"]);
    fs::write(f.path("a/other"), "mine\n").unwrap();

    // Another file changed upstream: both survive.
    f.commit("origin", "file", "two\n");
    assert_eq!(f.pull("a").outcome, Outcome::Updated { commits: 1 });
    assert_eq!(fs::read_to_string(f.path("a/other")).unwrap(), "mine\n");

    // The same file changed upstream: git refuses and nothing changes.
    f.commit("origin", "other", "two\n");
    let head = f.head("a");
    match f.pull("a").outcome {
        Outcome::Failed {
            step: Step::FastForward,
            message,
        } => assert!(message.contains("other"), "{message}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(f.head("a"), head);
    assert_eq!(fs::read_to_string(f.path("a/other")).unwrap(), "mine\n");
}

#[test]
fn skips_what_has_nothing_to_pull() {
    let Some(f) = Fixture::new() else { return };
    for name in ["detached", "local", "gone"] {
        f.clone(name);
    }
    f.run("detached", &["checkout", "-q", "--detach"]);
    f.run("local", &["checkout", "-q", "-b", "mine"]);
    f.run("gone", &["config", "branch.main.merge", "refs/heads/no"]);
    fs::create_dir(f.path("empty")).unwrap();
    f.run("empty", &["init", "-q"]);
    f.run("empty", &["remote", "add", "origin", "../origin"]);
    f.run("", &["clone", "-q", "--bare", "origin", "bare"]);

    let reasons: Vec<Outcome> = f
        .pull_with(
            &["detached", "local", "gone", "empty", "origin", "bare"],
            false,
        )
        .into_iter()
        .map(|repo| repo.outcome)
        .collect();
    let expected = [
        SkipReason::DetachedHead,
        SkipReason::NoUpstream,
        SkipReason::UpstreamGone,
        SkipReason::NoCommits,
        SkipReason::NoRemote,
        SkipReason::Bare,
    ];
    assert_eq!(reasons, expected.map(Outcome::Skipped));
}

#[test]
fn skips_submodules() {
    let Some(f) = Fixture::new() else { return };
    f.run("", &["init", "-q", "outer"]);
    f.run(
        "outer",
        &["submodule", "--quiet", "add", "../origin", "libs/sub"],
    );
    let outcome = f.pull("outer/libs/sub").outcome;
    assert_eq!(outcome, Outcome::Skipped(SkipReason::Submodule));
}

#[test]
fn a_failure_does_not_stop_the_others() {
    let Some(f) = Fixture::new() else { return };
    f.clone("a");
    f.clone("lost");
    f.run(
        "lost",
        &["remote", "set-url", "origin", "/nonexistent/repo"],
    );
    // Not a repository, but inside one: git must not go on to that one.
    fs::create_dir_all(f.path("a/broken/.git")).unwrap();
    f.commit("origin", "file", "two\n");

    let repos = f.pull_with(&["a/broken", "lost", "a"], false);
    let failed_at = |repo: &Repo| match &repo.outcome {
        Outcome::Failed { step, message } => {
            assert!(!message.is_empty());
            Some(*step)
        }
        _ => None,
    };
    assert_eq!(failed_at(&repos[0]), Some(Step::Read));
    assert_eq!(failed_at(&repos[1]), Some(Step::Fetch));
    assert_eq!(repos[2].outcome, Outcome::Updated { commits: 1 });
}

#[test]
fn worktrees_of_one_repository_take_turns() {
    let Some(f) = Fixture::new() else { return };
    f.clone("a");
    let names: Vec<String> = (0..6).map(|n| format!("w{n}")).collect();
    for name in &names {
        f.run("origin", &["branch", name]);
    }
    f.run("a", &["fetch", "-q"]);
    for name in &names {
        f.run("a", &["worktree", "add", "-q", &format!("../{name}"), name]);
    }
    for name in &names {
        f.run("origin", &["checkout", "-q", name]);
        f.commit("origin", "file", name);
    }

    let paths: Vec<PathBuf> = names.iter().map(|name| f.path(name)).collect();
    let done = AtomicUsize::new(0);
    let repos = pull_all(&paths, PullOptions::default(), &|| {
        done.fetch_add(1, Ordering::Relaxed);
    })
    .unwrap();
    assert_eq!(done.into_inner(), names.len());
    for (repo, name) in repos.iter().zip(&names) {
        assert_eq!(repo.branch.as_deref(), Some(name.as_str()));
        assert_eq!(repo.outcome, Outcome::Updated { commits: 1 });
    }
}
