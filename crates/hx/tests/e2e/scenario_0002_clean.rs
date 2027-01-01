//! End-to-end tests of `hx clean`. Every run deletes only inside a fresh
//! temporary directory.

use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::time::{Duration, SystemTime};

use predicates::prelude::*;
use tempfile::TempDir;

struct Hx {
    config_home: TempDir,
}

impl Hx {
    fn new() -> Result<Self> {
        Ok(Self {
            config_home: tempfile::tempdir()?,
        })
    }

    fn command(&self) -> Result<assert_cmd::Command> {
        let mut command = assert_cmd::Command::cargo_bin("hx")?;
        command
            .env("XDG_CONFIG_HOME", self.config_home.path())
            .env_remove("HX_CONFIG");
        Ok(command)
    }

    fn clean(&self, root: &Path, args: &[&str]) -> Result<assert_cmd::Command> {
        let mut command = self.command()?;
        command.arg("clean").arg(root).args(args);
        Ok(command)
    }
}

fn write(path: &Path, contents: &[u8], age_days: u64) -> Result<()> {
    fs::create_dir_all(path.parent().context("the path has a parent")?)?;
    fs::write(path, contents)?;
    let time = SystemTime::now() - Duration::from_secs(age_days * 86_400);
    fs::File::options()
        .write(true)
        .open(path)?
        .set_modified(time)?;
    Ok(())
}

fn fixture() -> Result<TempDir> {
    let tmp = tempfile::tempdir()?;
    let r = tmp.path();
    write(&r.join("fresh/Cargo.toml"), b"[package]\n", 0)?;
    write(&r.join("fresh/src/main.rs"), b"fn main() {}\n", 0)?;
    write(&r.join("fresh/target/debug/app"), &vec![7u8; 64 * 1024], 0)?;
    write(&r.join("stale/package.json"), b"{}\n", 400)?;
    write(&r.join("stale/node_modules/m/index.js"), b"x\n", 0)?;
    write(&r.join("py/.venv/pyvenv.cfg"), b"home = /usr\n", 0)?;
    write(&r.join("nomarker/target/file"), b"x\n", 0)?;
    write(&r.join(".hidden/p/Cargo.toml"), b"[package]\n", 0)?;
    write(&r.join(".hidden/p/target/file"), b"x\n", 0)?;
    Ok(tmp)
}

fn artifact_dirs(root: &Path) -> [PathBuf; 3] {
    [
        root.join("fresh/target"),
        root.join("stale/node_modules"),
        root.join("py/.venv"),
    ]
}

fn stdout_of(command: &mut assert_cmd::Command) -> Result<String> {
    let output = command.assert().success().get_output().stdout.clone();
    Ok(String::from_utf8(output)?)
}

fn git_installed() -> bool {
    Process::new("git").arg("--version").output().is_ok()
}

#[test]
fn dry_run_lists_candidates() {
    let hx = Hx::new().unwrap();
    let root = fixture().unwrap();
    let out = stdout_of(&mut hx.clean(root.path(), &["--dry-run"]).unwrap()).unwrap();
    for expected in [
        "target",
        "node_modules",
        ".venv",
        "Found 3 directories in 3 projects",
        "Dry run: nothing deleted.",
    ] {
        assert!(out.contains(expected), "missing {expected:?} in:\n{out}");
    }
    assert!(!out.contains("nomarker"), "{out}");
    assert!(!out.contains(".hidden"), "{out}");
    for dir in artifact_dirs(root.path()) {
        assert!(dir.exists(), "{} was deleted", dir.display());
    }
}

#[test]
fn older_than_keeps_only_stale_projects() {
    let hx = Hx::new().unwrap();
    let root = fixture().unwrap();
    let out = stdout_of(
        &mut hx
            .clean(root.path(), &["--older-than", "30d", "--dry-run"])
            .unwrap(),
    )
    .unwrap();
    assert!(out.contains("node_modules"), "{out}");
    assert!(out.contains("Found 1 directory in 1 project"), "{out}");
    assert!(!out.contains("fresh"), "{out}");
}

#[test]
fn yes_deletes_listed_directories() {
    let hx = Hx::new().unwrap();
    let root = fixture().unwrap();
    let r = root.path();
    let out = stdout_of(&mut hx.clean(r, &["--yes"]).unwrap()).unwrap();
    assert!(out.contains("Deleted 3 directories"), "{out}");
    for dir in artifact_dirs(r) {
        assert!(!dir.exists(), "{} still exists", dir.display());
    }
    for kept in [
        "fresh/src/main.rs",
        "stale/package.json",
        "nomarker/target/file",
        ".hidden/p/target/file",
    ] {
        assert!(r.join(kept).exists(), "{kept} was deleted");
    }
}

#[test]
fn hidden_flag_enters_hidden_directories() {
    let hx = Hx::new().unwrap();
    let root = fixture().unwrap();
    let out = stdout_of(&mut hx.clean(root.path(), &["--hidden", "--dry-run"]).unwrap()).unwrap();
    assert!(out.contains("Found 4 directories"), "{out}");
}

#[test]
fn without_terminal_requires_a_mode_flag() {
    let hx = Hx::new().unwrap();
    let root = fixture().unwrap();
    hx.clean(root.path(), &[])
        .unwrap()
        .assert()
        .code(2)
        .stderr(predicate::str::contains("not running in a terminal"));
    for dir in artifact_dirs(root.path()) {
        assert!(dir.exists(), "{} was deleted", dir.display());
    }
}

#[test]
fn dry_run_conflicts_with_yes() {
    let hx = Hx::new().unwrap();
    let root = fixture().unwrap();
    hx.clean(root.path(), &["--dry-run", "--yes"])
        .unwrap()
        .assert()
        .code(2);
    for dir in artifact_dirs(root.path()) {
        assert!(dir.exists(), "{} was deleted", dir.display());
    }
}

#[test]
fn invalid_age_is_usage_error() {
    let hx = Hx::new().unwrap();
    let root = fixture().unwrap();
    hx.clean(root.path(), &["--older-than", "6x", "--dry-run"])
        .unwrap()
        .assert()
        .code(2)
        .stderr(predicate::str::contains("invalid age"));
}

#[test]
fn missing_root_fails() {
    let hx = Hx::new().unwrap();
    let root = tempfile::tempdir().unwrap();
    hx.clean(&root.path().join("missing"), &["--dry-run"])
        .unwrap()
        .assert()
        .code(1)
        .stderr(predicate::str::contains("cannot scan"))
        .stderr(predicate::str::contains("(os error").count(1));
}

#[test]
fn empty_tree_reports_nothing_to_clean() {
    let hx = Hx::new().unwrap();
    let root = tempfile::tempdir().unwrap();
    hx.clean(root.path(), &["--dry-run"])
        .unwrap()
        .assert()
        .success()
        .stdout("Nothing to clean.\n");
}

#[test]
fn default_root_is_current_directory() {
    let hx = Hx::new().unwrap();
    let root = fixture().unwrap();
    let out = stdout_of(
        hx.command()
            .unwrap()
            .args(["clean", "--dry-run"])
            .current_dir(root.path()),
    )
    .unwrap();
    for project in ["fresh", "stale", "py"] {
        let suffix = format!("  {project}");
        assert!(
            out.lines().any(|line| line.ends_with(&suffix)),
            "no row for project {project} in:\n{out}"
        );
    }
}

#[test]
fn config_disables_and_adds_rules() {
    let hx = Hx::new().unwrap();
    let root = fixture().unwrap();
    write(&root.path().join("nomarker/file-marker"), b"", 0).unwrap();
    let config = root.path().join("config.toml");
    fs::write(
        &config,
        "[clean]\ndisable = [\"rust\"]\n\n[[clean.rules]]\nname = \"custom\"\ndirs = [\"target\"]\nmarkers = [\"file-marker\"]\n",
    )
    .unwrap();
    let mut command = hx.command().unwrap();
    command
        .arg("--config")
        .arg(&config)
        .arg("clean")
        .arg(root.path())
        .arg("--dry-run");
    let out = stdout_of(&mut command).unwrap();
    assert!(out.contains("nomarker"), "{out}");
    assert!(!out.contains("fresh"), "{out}");
}

#[test]
fn config_from_environment_is_used() {
    let hx = Hx::new().unwrap();
    let root = fixture().unwrap();
    let config = root.path().join("config.toml");
    fs::write(&config, "[clean]\ndisable = [\"node\"]\n").unwrap();
    let out = stdout_of(
        hx.clean(root.path(), &["--dry-run"])
            .unwrap()
            .env("HX_CONFIG", &config),
    )
    .unwrap();
    assert!(!out.contains("node_modules"), "{out}");
    assert!(out.contains("Found 2 directories"), "{out}");
}

#[test]
fn invalid_config_fails() {
    let hx = Hx::new().unwrap();
    let root = fixture().unwrap();
    let config = root.path().join("config.toml");
    fs::write(&config, "[clean]\ncolour = true\n").unwrap();
    let mut command = hx.command().unwrap();
    command
        .arg("--config")
        .arg(&config)
        .arg("clean")
        .arg(root.path())
        .arg("--dry-run");
    command
        .assert()
        .code(1)
        .stderr(predicate::str::contains("invalid config file"))
        .stderr(predicate::str::contains("unknown field `colour`").count(1));
}

#[test]
fn git_tracked_directories_are_skipped() {
    if !git_installed() {
        eprintln!("git not installed; skipping");
        return;
    }
    let hx = Hx::new().unwrap();
    let root = fixture().unwrap();
    let r = root.path();
    let git = |args: &[&str]| {
        let ok = Process::new("git")
            .arg("-C")
            .arg(r)
            .args(args)
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?} failed");
    };
    git(&["init", "-q"]);
    git(&["add", "-f", "fresh/target/debug/app"]);
    let assert = hx.clean(r, &["--dry-run"]).unwrap().assert().success();
    let output = assert.get_output();
    let out = String::from_utf8_lossy(&output.stdout);
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(!out.contains("fresh"), "{out}");
    assert!(out.contains("Found 2 directories"), "{out}");
    assert!(err.contains("contains files tracked by git"), "{err}");
}

#[test]
fn clean_agents_help_prints_only_clean_section() {
    let hx = Hx::new().unwrap();
    hx.command()
        .unwrap()
        .args(["clean", "--agents-help"])
        .assert()
        .success()
        .stdout(predicate::str::starts_with("## hx clean"));
    hx.command()
        .unwrap()
        .arg("--agents-help")
        .assert()
        .success()
        .stdout(
            predicate::str::contains("# hx agent reference")
                .and(predicate::str::contains("## hx clean")),
        );
}

fn json_of(command: &mut assert_cmd::Command) -> Result<serde_json::Value> {
    let assert = command.assert().success().stderr("");
    Ok(serde_json::from_slice(&assert.get_output().stdout)?)
}

#[test]
fn json_lists_what_a_dry_run_would_delete() {
    let hx = Hx::new().unwrap();
    let root = fixture().unwrap();
    let report = json_of(&mut hx.clean(root.path(), &["--dry-run", "--json"]).unwrap()).unwrap();
    assert_eq!(report["schema_version"], 1);
    assert_eq!(report["dry_run"], true);
    let artifacts = report["artifacts"].as_array().unwrap();
    assert_eq!(artifacts.len(), 3);
    assert!(artifacts.iter().all(|a| a["status"] == "would_delete"));
    let first = artifacts[0]["path"].as_str().unwrap();
    assert!(first.ends_with("fresh/target"), "{first}");
    let mut rules: Vec<&str> = artifacts
        .iter()
        .map(|a| a["rule"].as_str().unwrap())
        .collect();
    rules.sort_unstable();
    assert_eq!(rules, ["node", "python-venv", "rust"]);
    assert_eq!(report["summary"]["found"], 3);
    let venv = artifacts
        .iter()
        .find(|a| a["dir"] == ".venv")
        .expect("no .venv entry");
    assert!(venv["last_modified_unix"].is_null(), "{venv}");
    for dir in artifact_dirs(root.path()) {
        assert!(dir.exists(), "{} was deleted", dir.display());
    }
}

#[test]
fn json_reports_what_was_deleted() {
    let hx = Hx::new().unwrap();
    let root = fixture().unwrap();
    let report = json_of(&mut hx.clean(root.path(), &["--yes", "--json"]).unwrap()).unwrap();
    assert_eq!(report["dry_run"], false);
    let artifacts = report["artifacts"].as_array().unwrap();
    assert!(artifacts.iter().all(|a| a["status"] == "deleted"));
    assert_eq!(report["summary"]["deleted"], 3);
    assert_eq!(report["summary"]["failed"], 0);
    for dir in artifact_dirs(root.path()) {
        assert!(!dir.exists(), "{} still exists", dir.display());
    }
}

#[test]
fn json_of_an_empty_tree_lists_nothing() {
    let hx = Hx::new().unwrap();
    let root = tempfile::tempdir().unwrap();
    let report = json_of(&mut hx.clean(root.path(), &["--dry-run", "--json"]).unwrap()).unwrap();
    assert_eq!(report["artifacts"], serde_json::json!([]));
    assert_eq!(report["summary"]["found"], 0);
}

#[test]
fn json_requires_mode_flag() {
    let hx = Hx::new().unwrap();
    let root = fixture().unwrap();
    hx.clean(root.path(), &["--json"])
        .unwrap()
        .assert()
        .code(2)
        .stderr(predicate::str::contains(
            "--json requires --dry-run or --yes",
        ));
    for dir in artifact_dirs(root.path()) {
        assert!(dir.exists(), "{} was deleted", dir.display());
    }
}

#[cfg(unix)]
fn with_read_only(dir: &Path, action: impl FnOnce()) -> Result<bool> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o555))?;
    let enforced = fs::write(dir.join("probe"), b"").is_err();
    if enforced {
        action();
    }
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755))?;
    Ok(enforced)
}

#[cfg(unix)]
#[test]
fn failed_deletion_is_reported_and_exits_1() {
    let hx = Hx::new().unwrap();
    let root = fixture().unwrap();
    let r = root.path();
    let ran = with_read_only(&r.join("stale"), || {
        let assert = hx.clean(r, &["--yes"]).unwrap().assert().code(1);
        let output = assert.get_output();
        let out = String::from_utf8_lossy(&output.stdout);
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(out.contains("Deleted 2 directories"), "{out}");
        assert!(out.contains("; 1 failed."), "{out}");
        assert!(err.contains("error: cannot delete"), "{err}");
        assert!(err.contains("node_modules"), "{err}");
    })
    .unwrap();
    if !ran {
        eprintln!("permissions not enforced; skipping");
        return;
    }
    assert!(r.join("stale/node_modules").exists());
    assert!(!r.join("fresh/target").exists());
}

#[cfg(unix)]
#[test]
fn json_reports_a_failed_deletion() {
    let hx = Hx::new().unwrap();
    let root = fixture().unwrap();
    let r = root.path();
    with_read_only(&r.join("stale"), || {
        let assert = hx
            .clean(r, &["--yes", "--json"])
            .unwrap()
            .assert()
            .code(1)
            .stderr("");
        let report: serde_json::Value =
            serde_json::from_slice(&assert.get_output().stdout).unwrap();
        assert_eq!(report["summary"]["failed"], 1);
        assert_eq!(report["summary"]["deleted"], 2);
        let failed = report["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["status"] == "failed")
            .expect("no failed entry");
        assert_eq!(failed["dir"], "node_modules");
        assert!(failed["error"].is_string(), "{failed}");
    })
    .unwrap();
}

fn zero_fixture() -> Result<TempDir> {
    let tmp = tempfile::tempdir()?;
    let r = tmp.path();
    write(&r.join("video/trip.mov"), &vec![0; 200_000], 400)?;
    write(&r.join("photo.jpg"), &[0; 1000], 0)?;
    write(&r.join(".hidden.jpg"), &[0; 10], 0)?;
    let mut late = vec![0; 200_000];
    late.push(1);
    write(&r.join("late.bin"), &late, 0)?;
    write(&r.join("text.txt"), b"text\n", 0)?;
    write(&r.join("empty"), b"", 0)?;
    write(&r.join("p/Cargo.toml"), b"[package]\n", 0)?;
    write(&r.join("p/target/app"), b"x\n", 0)?;
    Ok(tmp)
}

#[test]
fn zero_bytes_lists_files_with_their_sizes() {
    let hx = Hx::new().unwrap();
    let root = zero_fixture().unwrap();
    let r = root.path();
    let out = stdout_of(&mut hx.clean(r, &["--zero-bytes", "--dry-run"]).unwrap()).unwrap();
    let rows: Vec<&str> = out.lines().collect();
    assert!(rows[1].contains("195.3 KiB  1 year ago"), "{out}");
    assert!(rows[1].ends_with("video/trip.mov"), "{out}");
    assert!(rows[2].ends_with("photo.jpg"), "{out}");
    assert_eq!(
        rows[3..],
        [
            "",
            "Found 2 files with only zero bytes (196.3 KiB).",
            "Dry run: nothing deleted."
        ]
    );
    assert!(r.join("video/trip.mov").exists());
    assert!(r.join("photo.jpg").exists());
}

#[test]
fn zero_bytes_deletes_only_zero_files() {
    let hx = Hx::new().unwrap();
    let root = zero_fixture().unwrap();
    let r = root.path();
    let out = stdout_of(&mut hx.clean(r, &["--zero-bytes", "--yes"]).unwrap()).unwrap();
    assert!(out.ends_with("Deleted 2 files (196.3 KiB).\n"), "{out}");
    assert!(!r.join("video/trip.mov").exists());
    assert!(!r.join("photo.jpg").exists());
    for kept in [
        "video",
        ".hidden.jpg",
        "late.bin",
        "text.txt",
        "empty",
        "p/Cargo.toml",
        "p/target/app",
    ] {
        assert!(r.join(kept).exists(), "{kept} was deleted");
    }
}

#[test]
fn zero_bytes_respects_hidden_and_age() {
    let hx = Hx::new().unwrap();
    let root = zero_fixture().unwrap();
    let list = |flag: &[&str]| {
        let args = [&["--zero-bytes", "--dry-run"], flag].concat();
        stdout_of(&mut hx.clean(root.path(), &args).unwrap()).unwrap()
    };
    let hidden = list(&["--hidden"]);
    assert!(hidden.contains("Found 3 files"), "{hidden}");
    assert!(hidden.contains(".hidden.jpg"), "{hidden}");
    let old = list(&["--older-than", "30d"]);
    assert!(old.contains("Found 1 file with"), "{old}");
    assert!(old.contains("trip.mov"), "{old}");
}

#[test]
fn zero_bytes_json_lists_files() {
    let hx = Hx::new().unwrap();
    let root = zero_fixture().unwrap();
    let run = |mode: &str| {
        json_of(
            &mut hx
                .clean(root.path(), &["--zero-bytes", "--json", mode])
                .unwrap(),
        )
        .unwrap()
    };
    let planned = run("--dry-run");
    let files = planned["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0]["size_bytes"], 200_000);
    assert_eq!(files[0]["age_days"], 400);
    assert_eq!(files[1]["size_bytes"], 1000);
    assert!(files.iter().all(|f| f["status"] == "would_delete"));
    assert_eq!(planned["summary"]["found_bytes"], 201_000);
    assert!(root.path().join("photo.jpg").exists());

    let done = run("--yes");
    assert_eq!(done["files"][0]["status"], "deleted");
    assert_eq!(done["summary"]["deleted"], 2);
    assert_eq!(done["summary"]["deleted_bytes"], 201_000);
    assert!(!root.path().join("photo.jpg").exists());
}

#[test]
fn zero_bytes_keeps_files_that_git_tracks() {
    if !git_installed() {
        eprintln!("git not installed; skipping");
        return;
    }
    let hx = Hx::new().unwrap();
    let root = zero_fixture().unwrap();
    let r = root.path();
    for args in [&["init", "-q"][..], &["add", "photo.jpg"]] {
        let status = Process::new("git").arg("-C").arg(r).args(args).status();
        assert!(status.unwrap().success(), "git {args:?} failed");
    }
    let assert = hx
        .clean(r, &["--zero-bytes", "--yes"])
        .unwrap()
        .assert()
        .success()
        .stderr(predicate::str::contains("photo.jpg: tracked by git"));
    let out = String::from_utf8_lossy(&assert.get_output().stdout);
    assert!(out.contains("Deleted 1 file "), "{out}");
    assert!(r.join("photo.jpg").exists());
    assert!(!r.join("video/trip.mov").exists());
}

#[test]
fn zero_bytes_without_matches_says_so() {
    let hx = Hx::new().unwrap();
    let root = fixture().unwrap();
    hx.clean(root.path(), &["--zero-bytes", "--dry-run"])
        .unwrap()
        .assert()
        .success()
        .stdout("No files with only zero bytes found.\n");
}

#[test]
fn zero_bytes_without_terminal_requires_a_mode_flag() {
    let hx = Hx::new().unwrap();
    let root = zero_fixture().unwrap();
    hx.clean(root.path(), &["--zero-bytes"])
        .unwrap()
        .assert()
        .code(2)
        .stderr(predicate::str::contains("not running in a terminal"));
    assert!(root.path().join("photo.jpg").exists());
}

#[cfg(unix)]
#[test]
fn zero_bytes_reports_failed_deletions() {
    let hx = Hx::new().unwrap();
    let root = zero_fixture().unwrap();
    let r = root.path();
    let ran = with_read_only(&r.join("video"), || {
        hx.clean(r, &["--zero-bytes", "--yes"])
            .unwrap()
            .assert()
            .code(1)
            .stdout(predicate::str::contains(
                "Deleted 1 file (1000 B); 1 failed.",
            ))
            .stderr(predicate::str::contains("error: cannot delete"));
    })
    .unwrap();
    if ran {
        assert!(r.join("video/trip.mov").exists());
        assert!(!r.join("photo.jpg").exists());
    }
}
