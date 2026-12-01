//! End-to-end tests of `hx dedup`. Every run works on directories inside a
//! fresh temporary directory, and its hash cache lives in another one: the
//! command deletes permanently and caches in the home directory.

use std::fs;
use std::path::{Path, PathBuf};

use predicates::prelude::*;
use tempfile::TempDir;

/// Runs hx with an empty config home and a private cache home.
struct Hx {
    config_home: TempDir,
    cache_home: TempDir,
}

impl Hx {
    fn new() -> Self {
        Self {
            config_home: tempfile::tempdir().unwrap(),
            cache_home: tempfile::tempdir().unwrap(),
        }
    }

    fn cmd(&self) -> assert_cmd::Command {
        let mut cmd = assert_cmd::Command::cargo_bin("hx").unwrap();
        cmd.env("XDG_CONFIG_HOME", self.config_home.path())
            .env("XDG_CACHE_HOME", self.cache_home.path())
            .env_remove("HX_CONFIG");
        cmd
    }

    /// `hx dedup --duplicates <dups> --originals <origs> <args>`
    fn dedup(&self, trees: &Trees, args: &[&str]) -> assert_cmd::Command {
        let mut cmd = self.cmd();
        cmd.arg("dedup")
            .arg("--duplicates")
            .arg(&trees.dups)
            .arg("--originals")
            .arg(&trees.origs)
            .args(args);
        cmd
    }

    fn cache_file(&self) -> PathBuf {
        self.cache_home.path().join("hx").join("dedup-hashes.json")
    }
}

/// `dups` and `origs` inside one temporary directory, canonical.
struct Trees {
    _tmp: TempDir,
    dups: PathBuf,
    origs: PathBuf,
}

/// Originals: photo.jpg, notes.txt. Duplicates: two copies of them under
/// other names (one in a subdirectory of its own), and one unique file.
fn trees() -> Trees {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let (dups, origs) = (root.join("dups"), root.join("origs"));
    write(&origs.join("2026/photo.jpg"), "photo bytes");
    write(&origs.join("notes.txt"), "some notes");
    write(&dups.join("import/IMG_0001.jpg"), "photo bytes");
    write(&dups.join("notes copy.txt"), "some notes");
    write(&dups.join("unique.txt"), "only here");
    Trees {
        _tmp: tmp,
        dups,
        origs,
    }
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn dry_run_lists_and_changes_nothing() {
    let hx = Hx::new();
    let t = trees();
    hx.dedup(&t, &["--dry-run"])
        .assert()
        .success()
        .stdout(predicate::str::contains("SIZE  DUPLICATE"))
        .stdout(predicate::str::contains("import/IMG_0001.jpg"))
        .stdout(predicate::str::contains("2026/photo.jpg"))
        .stdout(predicate::str::contains("notes copy.txt"))
        .stdout(predicate::str::contains("unique.txt").not())
        .stdout(predicate::str::contains("Found 2 duplicates"))
        .stdout(predicate::str::ends_with("Dry run: nothing changed.\n"));
    assert!(t.dups.join("import/IMG_0001.jpg").exists());
    assert!(t.dups.join("notes copy.txt").exists());
}

#[test]
fn yes_deletes_duplicates_and_emptied_directories() {
    let hx = Hx::new();
    let t = trees();
    hx.dedup(&t, &["--yes"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Deleted 2 files (21 B); removed 1 empty directory.",
        ));
    assert!(!t.dups.join("import").exists());
    assert!(!t.dups.join("notes copy.txt").exists());
    assert_eq!(
        fs::read_to_string(t.dups.join("unique.txt")).unwrap(),
        "only here"
    );
    assert!(t.dups.is_dir());
    assert!(t.origs.join("2026/photo.jpg").exists());
    assert!(t.origs.join("notes.txt").exists());
}

#[cfg(unix)]
#[test]
fn symlink_mode_links_to_the_originals() {
    let hx = Hx::new();
    let t = trees();
    hx.dedup(&t, &["--mode", "symlink", "--yes"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Replaced 2 files with symlinks (21 B).",
        ));
    let dup = t.dups.join("import/IMG_0001.jpg");
    assert!(fs::symlink_metadata(&dup).unwrap().file_type().is_symlink());
    assert_eq!(fs::read_link(&dup).unwrap(), t.origs.join("2026/photo.jpg"));
    assert_eq!(fs::read_to_string(&dup).unwrap(), "photo bytes");
}

#[cfg(unix)]
#[test]
fn hardlink_mode_shares_the_file_and_is_idempotent() {
    use std::os::unix::fs::MetadataExt;
    let hx = Hx::new();
    let t = trees();
    hx.dedup(&t, &["--mode", "hardlink", "--yes"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Replaced 2 files with hardlinks (21 B).",
        ));
    let dup = fs::metadata(t.dups.join("notes copy.txt")).unwrap();
    let orig = fs::metadata(t.origs.join("notes.txt")).unwrap();
    assert_eq!(dup.ino(), orig.ino());
    hx.dedup(&t, &["--mode", "hardlink", "--yes"])
        .assert()
        .success()
        .stdout(predicate::str::contains("No duplicates found."))
        .stderr(predicate::str::contains(
            "note: left out 2 files already hard-linked to an original",
        ));
}

#[test]
fn hashes_are_cached_in_the_cache_home() {
    let hx = Hx::new();
    let t = trees();
    hx.dedup(&t, &["--dry-run"]).assert().success();
    let text = fs::read_to_string(hx.cache_file()).unwrap();
    assert!(text.starts_with(r#"{"version":1,"#), "{text}");
    assert!(text.contains("notes copy.txt"), "{text}");
    // unique.txt has a size no original has: it was never hashed.
    assert!(!text.contains("unique.txt"), "{text}");
}

#[test]
fn a_broken_cache_is_a_warning() {
    let hx = Hx::new();
    let t = trees();
    write(&hx.cache_file(), "garbage");
    hx.dedup(&t, &["--dry-run"])
        .assert()
        .success()
        .stderr(predicate::str::contains("warning: ignored the hash cache"))
        .stdout(predicate::str::contains("Found 2 duplicates"));
    // It was replaced by a valid one.
    hx.dedup(&t, &["--dry-run"])
        .assert()
        .success()
        .stderr(predicate::str::is_empty());
}

#[test]
fn nothing_to_do() {
    let hx = Hx::new();
    let t = trees();
    fs::remove_file(t.origs.join("notes.txt")).unwrap();
    fs::remove_file(t.origs.join("2026/photo.jpg")).unwrap();
    hx.dedup(&t, &["--yes"])
        .assert()
        .success()
        .stdout("No duplicates found.\n");
}

#[test]
fn outside_a_terminal_a_mode_flag_is_required() {
    let hx = Hx::new();
    let t = trees();
    hx.dedup(&t, &[])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("not running in a terminal"));
    assert!(t.dups.join("notes copy.txt").exists());
}

#[test]
fn outside_a_terminal_both_directories_are_required() {
    let hx = Hx::new();
    let t = trees();
    hx.cmd()
        .args(["dedup", "--dry-run", "--originals"])
        .arg(&t.origs)
        .assert()
        .code(2)
        .stderr(predicate::str::contains(
            "pass --duplicates <DIR> and --originals <DIR>",
        ));
    hx.cmd()
        .args(["dedup", "--yes", "--duplicates"])
        .arg(&t.dups)
        .assert()
        .code(2);
    assert!(t.dups.join("notes copy.txt").exists());
}

#[test]
fn overlapping_directories_are_refused() {
    let hx = Hx::new();
    let t = trees();
    hx.cmd()
        .args(["dedup", "--yes", "--duplicates"])
        .arg(t.origs.join("2026"))
        .arg("--originals")
        .arg(&t.origs)
        .assert()
        .code(2)
        .stderr(predicate::str::contains("overlap"));
    hx.cmd()
        .args(["dedup", "--yes", "--duplicates"])
        .arg(&t.dups)
        .arg("--originals")
        .arg(t.dups.join("import"))
        .assert()
        .code(2);
    assert!(t.origs.join("2026/photo.jpg").exists());
    assert!(t.dups.join("import/IMG_0001.jpg").exists());
}

#[test]
fn a_missing_directory_is_a_runtime_error() {
    let hx = Hx::new();
    let t = trees();
    hx.cmd()
        .args(["dedup", "--dry-run", "--duplicates"])
        .arg(t.dups.join("missing"))
        .arg("--originals")
        .arg(&t.origs)
        .assert()
        .code(1)
        .stderr(predicate::str::contains("error: cannot scan"));
}

#[test]
fn unknown_mode_is_a_usage_error() {
    let hx = Hx::new();
    let t = trees();
    hx.dedup(&t, &["--mode", "copy", "--dry-run"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains(
            "expected one of delete, symlink, hardlink",
        ));
}

#[test]
fn min_size_and_hidden() {
    let hx = Hx::new();
    let t = trees();
    write(&t.origs.join(".config/x"), "hidden twin");
    write(&t.dups.join(".config/x"), "hidden twin");
    hx.dedup(&t, &["--dry-run", "--min-size", "11"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Found 1 duplicate (11 B)."));
    hx.dedup(&t, &["--dry-run", "--hidden"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Found 3 duplicates"));
}

fn json(output: &[u8]) -> serde_json::Value {
    serde_json::from_slice(output).expect("stdout is one JSON object")
}

#[test]
fn json_dry_run_report() {
    let hx = Hx::new();
    let t = trees();
    let output = hx.dedup(&t, &["--dry-run", "--json"]).output().unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let report = json(&output.stdout);
    assert_eq!(report["schema_version"], 1);
    assert_eq!(report["dry_run"], true);
    assert_eq!(report["mode"], "delete");
    assert_eq!(report["duplicates"], t.dups.to_str().unwrap());
    assert_eq!(report["originals"][0], t.origs.to_str().unwrap());
    assert_eq!(report["cache"], hx.cache_file().to_str().unwrap());
    let files = report["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(
        files[0]["path"],
        t.dups.join("import/IMG_0001.jpg").to_str().unwrap()
    );
    assert_eq!(
        files[0]["original"],
        t.origs.join("2026/photo.jpg").to_str().unwrap()
    );
    assert_eq!(files[0]["status"], "would_delete");
    let summary = &report["summary"];
    assert_eq!(summary["duplicate_files"], 3);
    assert_eq!(summary["original_files"], 2);
    assert_eq!(summary["found"], 2);
    assert_eq!(summary["found_bytes"], 21);
    assert_eq!(summary["done"], 0);
}

#[test]
fn json_report_after_acting() {
    let hx = Hx::new();
    let t = trees();
    hx.dedup(&t, &["--dry-run", "--json"]).assert().success();
    let output = hx
        .dedup(&t, &["--yes", "--json", "--mode", "hardlink"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let report = json(&output.stdout);
    assert_eq!(report["dry_run"], false);
    assert_eq!(report["files"][1]["status"], "hardlinked");
    // The dry run hashed everything needed; this run read nothing.
    assert_eq!(report["summary"]["hashed"], 0);
    assert_eq!(report["summary"]["cache_hits"], 4);
    assert_eq!(report["summary"]["done"], 2);
}

#[test]
fn json_needs_a_mode_flag_and_both_directories() {
    let hx = Hx::new();
    let t = trees();
    hx.dedup(&t, &["--json"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains(
            "--json requires --dry-run or --yes",
        ));
    hx.cmd()
        .args(["dedup", "--json", "--dry-run"])
        .assert()
        .code(2)
        .stdout(predicate::str::is_empty());
}

#[test]
fn agents_help_for_dedup() {
    let hx = Hx::new();
    hx.cmd()
        .args(["dedup", "--agents-help"])
        .assert()
        .success()
        .stdout(predicate::str::starts_with("## hx dedup\n"));
}
