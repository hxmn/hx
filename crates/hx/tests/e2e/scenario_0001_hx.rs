use anyhow::Result;
use predicates::prelude::*;

fn hx() -> Result<assert_cmd::Command> {
    Ok(assert_cmd::Command::cargo_bin("hx")?)
}

#[test]
fn version_prints_name_and_version() {
    hx().unwrap()
        .arg("--version")
        .assert()
        .success()
        .stdout(format!("hx {}\n", env!("CARGO_PKG_VERSION")));
}

#[test]
fn help_prints_usage() {
    hx().unwrap()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("Usage:"));
}

#[test]
fn no_arguments_prints_help_and_exits_2() {
    hx().unwrap()
        .assert()
        .code(2)
        .stderr(predicate::str::contains("Usage:"));
}

#[test]
fn changelog_prints_current_section() {
    hx().unwrap()
        .arg("--changelog")
        .assert()
        .success()
        .stdout(predicate::str::starts_with("## ["));
}

#[test]
fn full_changelog_prints_whole_file() {
    hx().unwrap()
        .arg("--full-changelog")
        .assert()
        .success()
        .stdout(predicate::str::starts_with("# Changelog"));
}

#[test]
fn changelog_flags_conflict() {
    hx().unwrap()
        .args(["--changelog", "--full-changelog"])
        .assert()
        .code(2);
}

#[test]
fn completion_prints_a_script_for_each_shell() {
    for shell in ["bash", "zsh", "fish", "elvish", "powershell"] {
        hx().unwrap()
            .args(["completion", shell])
            .assert()
            .success()
            .stdout(predicate::str::contains("dedup"));
    }
}

#[test]
fn completion_ignores_a_broken_config() {
    hx().unwrap()
        .args(["completion", "bash"])
        .env("HX_CONFIG", "/nonexistent/hx/config.toml")
        .assert()
        .success();
}

#[test]
fn completion_rejects_an_unknown_shell() {
    hx().unwrap().args(["completion", "tcsh"]).assert().code(2);
}

#[test]
fn agents_help_prints_reference() {
    hx().unwrap()
        .arg("--agents-help")
        .assert()
        .success()
        .stdout(predicate::str::starts_with("# hx agent reference"));
}

#[test]
fn agents_help_needs_no_arguments_of_the_command() {
    hx().unwrap()
        .args(["clone", "--agents-help"])
        .assert()
        .success()
        .stdout(predicate::str::starts_with("## hx clone\n"));
}
