//! End-to-end tests of `hx disk-info`. They never use sudo and never test a
//! device: that would depend on the machine.

use anyhow::Result;
use std::path::PathBuf;

use predicates::prelude::*;
use tempfile::TempDir;

fn disk_info(config: &TempDir, args: &[&str]) -> Result<assert_cmd::Command> {
    let mut command = assert_cmd::Command::cargo_bin("hx")?;
    command
        .arg("disk-info")
        .args(args)
        .env("XDG_CONFIG_HOME", config.path())
        .env_remove("HX_CONFIG");
    Ok(command)
}

fn any_disk() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        return Some("/dev/disk0".into());
    }
    let ids = std::fs::read_dir("/sys/block").ok()?.flatten();
    let mut paths = ids.map(|id| PathBuf::from("/dev").join(id.file_name()));
    paths.find(|path| path.exists())
}

#[test]
fn a_disk_is_described_without_root_and_without_colors() {
    let Some(disk) = any_disk() else {
        eprintln!("no disk; skipping");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let disk = disk.to_string_lossy();
    disk_info(&tmp, &[&disk, "--no-sudo", "--no-color"])
        .unwrap()
        .assert()
        .success()
        .stdout(predicate::str::contains("Layers ──"))
        .stdout(predicate::str::contains(format!("  {disk}\n")))
        .stdout(predicate::str::contains("\u{1b}").not());
}

#[test]
fn json_is_one_report_and_nothing_else() {
    let Some(disk) = any_disk() else {
        eprintln!("no disk; skipping");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let output = disk_info(&tmp, &[&disk.to_string_lossy(), "--no-sudo", "--json"])
        .unwrap()
        .assert()
        .success()
        .stderr("")
        .get_output()
        .stdout
        .clone();
    let report: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(report["schema_version"], 1);
    let layers = report["layers"].as_array().unwrap();
    let selected = layers
        .iter()
        .find(|layer| layer["id"] == report["selected"]);
    assert_eq!(selected.unwrap()["path"], *disk.to_string_lossy());
    assert!(report["drives"][0]["path"].is_string());
    assert!(report["tests"].is_null());
}

#[test]
fn json_never_asks_for_a_drive() {
    let tmp = tempfile::tempdir().unwrap();
    disk_info(&tmp, &["--json"])
        .unwrap()
        .assert()
        .failure()
        .stdout("");
}

#[test]
fn something_that_is_no_disk_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("file");
    std::fs::write(&file, "x").unwrap();
    disk_info(&tmp, &[&file.to_string_lossy()])
        .unwrap()
        .assert()
        .code(1)
        .stdout("")
        .stderr(predicate::str::contains("is not a disk"));
    disk_info(&tmp, &["/nonexistent/disk"])
        .unwrap()
        .assert()
        .code(1)
        .stderr(predicate::str::contains("cannot read /nonexistent/disk"))
        .stderr(predicate::str::contains("(os error").count(1));
}

#[test]
fn without_a_device_and_a_terminal_the_drives_are_not_asked_for() {
    let tmp = tempfile::tempdir().unwrap();
    let output = disk_info(&tmp, &[]).unwrap().assert().failure().stdout("");
    let output = output.get_output();
    let stderr = String::from_utf8_lossy(&output.stderr);
    match output.status.code() {
        Some(2) => assert!(stderr.contains("name a device: /dev/"), "{stderr}"),
        _ => assert!(stderr.contains("found no drive"), "{stderr}"),
    }
}

#[test]
fn di_is_short_for_disk_info() {
    assert_cmd::Command::cargo_bin("hx")
        .unwrap()
        .args(["di", "--agents-help"])
        .assert()
        .success()
        .stdout(predicate::str::starts_with("## hx disk-info"));
}

#[test]
fn the_root_helper_stays_hidden_and_refuses_people() {
    let hx = || assert_cmd::Command::cargo_bin("hx").unwrap();
    hx().arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("__disk-info-root").not());
    for args in [&["__disk-info-root"][..], &["__disk-info-root", "/dev/sda"]] {
        hx().args(args)
            .assert()
            .code(1)
            .stderr(predicate::str::contains("started by hx disk-info"));
    }
}
