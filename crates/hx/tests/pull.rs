//! End-to-end tests of `hx pull`, on repositories in a temporary directory.

use std::fs;
use std::path::Path;
use std::process::Command as Process;

use predicates::prelude::*;
use tempfile::TempDir;

/// Keeps the developer's own git configuration out of a test.
const GIT_ENV: &[(&str, &str)] = &[
    ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ("GIT_CONFIG_NOSYSTEM", "1"),
    ("GIT_AUTHOR_NAME", "t"),
    ("GIT_AUTHOR_EMAIL", "t@example.com"),
    ("GIT_COMMITTER_NAME", "t"),
    ("GIT_COMMITTER_EMAIL", "t@example.com"),
];

/// Runs `hx pull` in `dir` with an empty config home.
fn pull(dir: &Path, args: &[&str]) -> assert_cmd::Command {
    let mut cmd = assert_cmd::Command::cargo_bin("hx").unwrap();
    cmd.arg("pull")
        .args(args)
        .current_dir(dir)
        .env("XDG_CONFIG_HOME", dir.join("no-config"))
        .env_remove("HX_CONFIG")
        .envs(GIT_ENV.iter().copied());
    cmd
}

fn git(dir: &Path, args: &[&str]) {
    let output = Process::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .envs(GIT_ENV.iter().copied())
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
}

fn commit(repo: &Path, file: &str, text: &str) {
    fs::write(repo.join(file), text).unwrap();
    git(repo, &["add", file]);
    git(repo, &["commit", "-q", "-m", "x"]);
}

/// `origin` has one commit more than its clones `work/new` and
/// `work/diverged`; the latter also has one of its own. `None` when git is
/// not installed.
fn fixture() -> Option<TempDir> {
    if Process::new("git").arg("--version").output().is_err() {
        eprintln!("git not installed; skipping");
        return None;
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir_all(root.join("origin")).unwrap();
    fs::create_dir_all(root.join("work")).unwrap();
    git(&root.join("origin"), &["init", "-q", "-b", "main"]);
    commit(&root.join("origin"), "file", "one\n");
    git(root, &["clone", "-q", "origin", "work/new"]);
    git(root, &["clone", "-q", "origin", "work/diverged"]);
    commit(&root.join("work/diverged"), "mine", "x\n");
    commit(&root.join("origin"), "file", "two\n");
    Some(tmp)
}

fn file(tmp: &TempDir) -> String {
    fs::read_to_string(tmp.path().join("work/new/file")).unwrap()
}

#[test]
fn pulls_the_repositories_below_the_current_directory() {
    let Some(tmp) = fixture() else { return };
    pull(&tmp.path().join("work"), &[])
        .assert()
        .code(1)
        .stdout(predicate::str::contains("updated   main    1 commit"))
        .stdout(predicate::str::contains("1 ahead, 1 behind  diverged"))
        .stdout(predicate::str::contains(
            "2 repositories: 1 updated, 1 diverged.",
        ));
    assert_eq!(file(&tmp), "two\n");

    pull(tmp.path(), &["work/new"])
        .assert()
        .success()
        .stdout("1 repository: 1 up to date.\n");
}

#[test]
fn fetch_only_changes_no_files() {
    let Some(tmp) = fixture() else { return };
    pull(&tmp.path().join("work"), &["--fetch-only"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "2 repositories: 1 behind, 1 diverged.",
        ));
    assert_eq!(file(&tmp), "one\n");
}

#[test]
fn json_lists_every_repository() {
    let Some(tmp) = fixture() else { return };
    let output = pull(tmp.path(), &["--json"])
        .assert()
        .code(1)
        .stderr("")
        .get_output()
        .stdout
        .clone();
    let report: serde_json::Value = serde_json::from_slice(&output).unwrap();
    let repos = report["repositories"].as_array().unwrap();
    let statuses: Vec<&str> = repos
        .iter()
        .map(|repo| repo["status"].as_str().unwrap())
        .collect();
    // Sorted by path: origin, work/diverged, work/new.
    assert_eq!(statuses, ["skipped", "diverged", "updated"]);
    assert_eq!(repos[0]["reason"], "no_remote");
    assert_eq!(repos[2]["upstream"], "origin/main");
    assert_eq!(repos[2]["behind"], 1);
    assert_eq!(report["summary"]["found"], 3);
}

#[test]
fn a_failed_fetch_shows_what_git_said() {
    let Some(tmp) = fixture() else { return };
    let new = tmp.path().join("work/new");
    git(&new, &["remote", "set-url", "origin", "/nonexistent/repo"]);
    pull(&new, &[])
        .assert()
        .code(1)
        .stdout(predicate::str::contains("cannot fetch"))
        .stderr(predicate::str::contains("/nonexistent/repo"));
}

#[test]
fn nothing_found_is_a_success() {
    let tmp = tempfile::tempdir().unwrap();
    pull(tmp.path(), &[])
        .assert()
        .success()
        .stdout("No git repositories found.\n");
    pull(tmp.path(), &["missing"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("cannot scan missing"));
}
