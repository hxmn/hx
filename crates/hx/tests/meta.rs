use predicates::prelude::*;

fn hx() -> assert_cmd::Command {
    assert_cmd::Command::cargo_bin("hx").unwrap()
}

#[test]
fn version_prints_name_and_version() {
    hx().arg("--version")
        .assert()
        .success()
        .stdout(format!("hx {}\n", env!("CARGO_PKG_VERSION")));
}

#[test]
fn help_prints_usage() {
    hx().arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("Usage:"));
}

#[test]
fn no_arguments_prints_help_and_exits_2() {
    hx().assert()
        .code(2)
        .stderr(predicate::str::contains("Usage:"));
}
