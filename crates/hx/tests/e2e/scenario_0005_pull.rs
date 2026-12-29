//! End-to-end tests of `hx pull`, on repositories in a temporary directory.

use anyhow::Result;
use std::fs;
use std::path::Path;
use std::process::Command as Process;

use predicates::prelude::*;
use tempfile::TempDir;

const GIT_ENV: &[(&str, &str)] = &[
    ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ("GIT_CONFIG_NOSYSTEM", "1"),
    ("GIT_AUTHOR_NAME", "t"),
    ("GIT_AUTHOR_EMAIL", "t@example.com"),
    ("GIT_COMMITTER_NAME", "t"),
    ("GIT_COMMITTER_EMAIL", "t@example.com"),
];

fn pull(dir: &Path, args: &[&str]) -> Result<assert_cmd::Command> {
    let mut command = assert_cmd::Command::cargo_bin("hx")?;
    command
        .arg("pull")
        .args(args)
        .current_dir(dir)
        .env("XDG_CONFIG_HOME", dir.join("no-config"))
        .env_remove("HX_CONFIG")
        .envs(GIT_ENV.iter().copied());
    Ok(command)
}

fn git(dir: &Path, args: &[&str]) -> Result<()> {
    let output = Process::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .envs(GIT_ENV.iter().copied())
        .output()?;
    assert!(output.status.success(), "git {args:?}: {output:?}");
    Ok(())
}

fn commit(repository: &Path, file: &str, text: &str) -> Result<()> {
    fs::write(repository.join(file), text)?;
    git(repository, &["add", file])?;
    git(repository, &["commit", "-q", "-m", "x"])?;
    Ok(())
}

fn fixture() -> Result<Option<TempDir>> {
    if Process::new("git").arg("--version").output().is_err() {
        eprintln!("git not installed; skipping");
        return Ok(None);
    }
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::create_dir_all(root.join("origin"))?;
    fs::create_dir_all(root.join("work"))?;
    git(&root.join("origin"), &["init", "-q", "-b", "main"])?;
    commit(&root.join("origin"), "file", "one\n")?;
    git(root, &["clone", "-q", "origin", "work/new"])?;
    git(root, &["clone", "-q", "origin", "work/diverged"])?;
    commit(&root.join("work/diverged"), "mine", "x\n")?;
    commit(&root.join("origin"), "file", "two\n")?;
    Ok(Some(tmp))
}

fn file(temp_dir: &TempDir) -> Result<String> {
    Ok(fs::read_to_string(temp_dir.path().join("work/new/file"))?)
}

#[test]
fn pulls_the_repositories_below_the_current_directory() {
    let Some(tmp) = fixture().unwrap() else {
        return;
    };
    pull(&tmp.path().join("work"), &[])
        .unwrap()
        .assert()
        .code(1)
        .stdout(predicate::str::contains("updated   main    1 commit"))
        .stdout(predicate::str::contains("1 ahead, 1 behind  diverged"))
        .stdout(predicate::str::contains(
            "2 repositories: 1 updated, 1 diverged.",
        ));
    assert_eq!(file(&tmp).unwrap(), "two\n");

    pull(tmp.path(), &["work/new"])
        .unwrap()
        .assert()
        .success()
        .stdout("1 repository: 1 up to date.\n");
}

#[test]
fn fetch_only_changes_no_files() {
    let Some(tmp) = fixture().unwrap() else {
        return;
    };
    pull(&tmp.path().join("work"), &["--fetch-only"])
        .unwrap()
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "2 repositories: 1 behind, 1 diverged.",
        ));
    assert_eq!(file(&tmp).unwrap(), "one\n");
}

#[test]
fn json_lists_every_repository() {
    let Some(tmp) = fixture().unwrap() else {
        return;
    };
    let output = pull(tmp.path(), &["--json"])
        .unwrap()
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
    assert_eq!(statuses, ["skipped", "diverged", "updated"]);
    assert_eq!(repos[0]["reason"], "no_remote");
    assert_eq!(repos[2]["upstream"], "origin/main");
    assert_eq!(repos[2]["behind"], 1);
    assert_eq!(report["summary"]["found"], 3);
}

#[test]
fn a_failed_fetch_shows_what_git_said() {
    let Some(tmp) = fixture().unwrap() else {
        return;
    };
    let new = tmp.path().join("work/new");
    git(&new, &["remote", "set-url", "origin", "/nonexistent/repo"]).unwrap();
    pull(&new, &[])
        .unwrap()
        .assert()
        .code(1)
        .stdout(predicate::str::contains("cannot fetch"))
        .stderr(predicate::str::contains("/nonexistent/repo"));
}

#[test]
fn nothing_found_is_a_success() {
    let tmp = tempfile::tempdir().unwrap();
    pull(tmp.path(), &[])
        .unwrap()
        .assert()
        .success()
        .stdout("No git repositories found.\n");
    pull(tmp.path(), &["missing"])
        .unwrap()
        .assert()
        .code(1)
        .stderr(predicate::str::contains("cannot scan missing"))
        .stderr(predicate::str::contains("(os error").count(1));
}
