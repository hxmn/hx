//! End-to-end tests of `hx clean`. Every run deletes only inside a fresh
//! temporary directory.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::time::{Duration, SystemTime};

use predicates::prelude::*;
use tempfile::TempDir;

/// Runs hx with an empty config home so the developer's own config never
/// leaks into a test.
struct Hx {
    config_home: TempDir,
}

impl Hx {
    fn new() -> Self {
        Self {
            config_home: tempfile::tempdir().unwrap(),
        }
    }

    fn cmd(&self) -> assert_cmd::Command {
        let mut cmd = assert_cmd::Command::cargo_bin("hx").unwrap();
        cmd.env("XDG_CONFIG_HOME", self.config_home.path())
            .env_remove("HX_CONFIG");
        cmd
    }

    fn clean(&self, root: &Path, args: &[&str]) -> assert_cmd::Command {
        let mut cmd = self.cmd();
        cmd.arg("clean").arg(root).args(args);
        cmd
    }
}

fn write(path: &Path, contents: &[u8], age_days: u64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
    let time = SystemTime::now() - Duration::from_secs(age_days * 86_400);
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(time)
        .unwrap();
}

/// The fixture of plan step 12.
fn fixture() -> TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    write(&r.join("fresh/Cargo.toml"), b"[package]\n", 0);
    write(&r.join("fresh/src/main.rs"), b"fn main() {}\n", 0);
    write(&r.join("fresh/target/debug/app"), &[7u8; 64 * 1024], 0);
    write(&r.join("stale/package.json"), b"{}\n", 400);
    write(&r.join("stale/node_modules/m/index.js"), b"x\n", 0);
    write(&r.join("py/.venv/pyvenv.cfg"), b"home = /usr\n", 0);
    write(&r.join("nomarker/target/file"), b"x\n", 0);
    write(&r.join(".hidden/p/Cargo.toml"), b"[package]\n", 0);
    write(&r.join(".hidden/p/target/file"), b"x\n", 0);
    tmp
}

fn artifact_dirs(root: &Path) -> [PathBuf; 3] {
    [
        root.join("fresh/target"),
        root.join("stale/node_modules"),
        root.join("py/.venv"),
    ]
}

fn stdout_of(cmd: &mut assert_cmd::Command) -> String {
    let output = cmd.assert().success().get_output().stdout.clone();
    String::from_utf8(output).unwrap()
}

fn git_installed() -> bool {
    Process::new("git").arg("--version").output().is_ok()
}

#[test]
fn dry_run_lists_candidates() {
    let hx = Hx::new();
    let root = fixture();
    let out = stdout_of(&mut hx.clean(root.path(), &["--dry-run"]));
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
    let hx = Hx::new();
    let root = fixture();
    let out = stdout_of(&mut hx.clean(root.path(), &["--older-than", "30d", "--dry-run"]));
    assert!(out.contains("node_modules"), "{out}");
    assert!(out.contains("Found 1 directory in 1 project"), "{out}");
    assert!(!out.contains("fresh"), "{out}");
}

#[test]
fn yes_deletes_listed_directories() {
    let hx = Hx::new();
    let root = fixture();
    let r = root.path();
    let out = stdout_of(&mut hx.clean(r, &["--yes"]));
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
    let hx = Hx::new();
    let root = fixture();
    let out = stdout_of(&mut hx.clean(root.path(), &["--hidden", "--dry-run"]));
    assert!(out.contains("Found 4 directories"), "{out}");
}

#[test]
fn without_terminal_requires_a_mode_flag() {
    let hx = Hx::new();
    let root = fixture();
    hx.clean(root.path(), &[])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("not running in a terminal"));
    for dir in artifact_dirs(root.path()) {
        assert!(dir.exists(), "{} was deleted", dir.display());
    }
}

#[test]
fn dry_run_conflicts_with_yes() {
    let hx = Hx::new();
    let root = fixture();
    hx.clean(root.path(), &["--dry-run", "--yes"])
        .assert()
        .code(2);
    for dir in artifact_dirs(root.path()) {
        assert!(dir.exists(), "{} was deleted", dir.display());
    }
}

#[test]
fn invalid_age_is_usage_error() {
    let hx = Hx::new();
    let root = fixture();
    hx.clean(root.path(), &["--older-than", "6x", "--dry-run"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("invalid age"));
}

#[test]
fn missing_root_fails() {
    let hx = Hx::new();
    let root = tempfile::tempdir().unwrap();
    hx.clean(&root.path().join("missing"), &["--dry-run"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("cannot scan"));
}

#[test]
fn empty_tree_reports_nothing_to_clean() {
    let hx = Hx::new();
    let root = tempfile::tempdir().unwrap();
    hx.clean(root.path(), &["--dry-run"])
        .assert()
        .success()
        .stdout("Nothing to clean.\n");
}

#[test]
fn default_root_is_current_directory() {
    let hx = Hx::new();
    let root = fixture();
    let out = stdout_of(
        hx.cmd()
            .args(["clean", "--dry-run"])
            .current_dir(root.path()),
    );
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
    let hx = Hx::new();
    let root = fixture();
    write(&root.path().join("nomarker/file-marker"), b"", 0);
    let config = root.path().join("config.toml");
    fs::write(
        &config,
        "[clean]\ndisable = [\"rust\"]\n\n[[clean.rules]]\nname = \"custom\"\ndirs = [\"target\"]\nmarkers = [\"file-marker\"]\n",
    )
    .unwrap();
    let mut cmd = hx.cmd();
    cmd.arg("--config")
        .arg(&config)
        .arg("clean")
        .arg(root.path())
        .arg("--dry-run");
    let out = stdout_of(&mut cmd);
    assert!(out.contains("nomarker"), "{out}");
    assert!(!out.contains("fresh"), "{out}");
}

#[test]
fn config_from_environment_is_used() {
    let hx = Hx::new();
    let root = fixture();
    let config = root.path().join("config.toml");
    fs::write(&config, "[clean]\ndisable = [\"node\"]\n").unwrap();
    let out = stdout_of(
        hx.clean(root.path(), &["--dry-run"])
            .env("HX_CONFIG", &config),
    );
    assert!(!out.contains("node_modules"), "{out}");
    assert!(out.contains("Found 2 directories"), "{out}");
}

#[test]
fn invalid_config_fails() {
    let hx = Hx::new();
    let root = fixture();
    let config = root.path().join("config.toml");
    fs::write(&config, "[clean]\ncolour = true\n").unwrap();
    let mut cmd = hx.cmd();
    cmd.arg("--config")
        .arg(&config)
        .arg("clean")
        .arg(root.path())
        .arg("--dry-run");
    cmd.assert()
        .code(1)
        .stderr(predicate::str::contains("invalid config file"));
}

#[test]
fn git_tracked_directories_are_skipped() {
    if !git_installed() {
        eprintln!("git not installed; skipping");
        return;
    }
    let hx = Hx::new();
    let root = fixture();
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
    let assert = hx.clean(r, &["--dry-run"]).assert().success();
    let output = assert.get_output();
    let out = String::from_utf8_lossy(&output.stdout);
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(!out.contains("fresh"), "{out}");
    assert!(out.contains("Found 2 directories"), "{out}");
    assert!(err.contains("contains files tracked by git"), "{err}");
}

#[test]
fn clean_agents_help_prints_only_clean_section() {
    let hx = Hx::new();
    hx.cmd()
        .args(["clean", "--agents-help"])
        .assert()
        .success()
        .stdout(predicate::str::starts_with("## hx clean"));
    hx.cmd().arg("--agents-help").assert().success().stdout(
        predicate::str::contains("# hx agent reference")
            .and(predicate::str::contains("## hx clean")),
    );
}

fn json_of(cmd: &mut assert_cmd::Command) -> serde_json::Value {
    let assert = cmd.assert().success().stderr("");
    serde_json::from_slice(&assert.get_output().stdout).unwrap()
}

#[test]
fn json_dry_run_report() {
    let hx = Hx::new();
    let root = fixture();
    let report = json_of(&mut hx.clean(root.path(), &["--dry-run", "--json"]));
    assert_eq!(report["schema_version"], 1);
    assert_eq!(report["dry_run"], true);
    let artifacts = report["artifacts"].as_array().unwrap();
    assert_eq!(artifacts.len(), 3);
    assert!(artifacts.iter().all(|a| a["status"] == "would_delete"));
    // The largest comes first; the two small ones can sort either way
    // depending on the filesystem.
    let first = artifacts[0]["path"].as_str().unwrap();
    assert!(first.ends_with("fresh/target"), "{first}");
    let mut rules: Vec<&str> = artifacts
        .iter()
        .map(|a| a["rule"].as_str().unwrap())
        .collect();
    rules.sort();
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
fn json_yes_report() {
    let hx = Hx::new();
    let root = fixture();
    let report = json_of(&mut hx.clean(root.path(), &["--yes", "--json"]));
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
fn json_empty_tree_report() {
    let hx = Hx::new();
    let root = tempfile::tempdir().unwrap();
    let report = json_of(&mut hx.clean(root.path(), &["--dry-run", "--json"]));
    assert_eq!(report["artifacts"], serde_json::json!([]));
    assert_eq!(report["summary"]["found"], 0);
}

#[test]
fn json_requires_mode_flag() {
    let hx = Hx::new();
    let root = fixture();
    hx.clean(root.path(), &["--json"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains(
            "--json requires --dry-run or --yes",
        ));
    for dir in artifact_dirs(root.path()) {
        assert!(dir.exists(), "{} was deleted", dir.display());
    }
}

/// Makes `dir` read-only so its children cannot be removed, runs `f`, then
/// restores the permissions so the temp dir can be cleaned up. Returns false
/// when permissions are not enforced (running as root).
#[cfg(unix)]
fn with_read_only(dir: &Path, f: impl FnOnce()) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o555)).unwrap();
    let enforced = fs::write(dir.join("probe"), b"").is_err();
    if enforced {
        f();
    }
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).unwrap();
    enforced
}

#[cfg(unix)]
#[test]
fn failed_deletion_is_reported_and_exits_1() {
    let hx = Hx::new();
    let root = fixture();
    let r = root.path();
    let ran = with_read_only(&r.join("stale"), || {
        let assert = hx.clean(r, &["--yes"]).assert().code(1);
        let output = assert.get_output();
        let out = String::from_utf8_lossy(&output.stdout);
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(out.contains("Deleted 2 directories"), "{out}");
        assert!(out.contains("; 1 failed."), "{out}");
        assert!(err.contains("error: cannot delete"), "{err}");
        assert!(err.contains("node_modules"), "{err}");
    });
    if !ran {
        eprintln!("permissions not enforced; skipping");
        return;
    }
    assert!(r.join("stale/node_modules").exists());
    assert!(!r.join("fresh/target").exists());
}

#[cfg(unix)]
#[test]
fn failed_deletion_in_json_report() {
    let hx = Hx::new();
    let root = fixture();
    let r = root.path();
    with_read_only(&r.join("stale"), || {
        let assert = hx
            .clean(r, &["--yes", "--json"])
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
    });
}
