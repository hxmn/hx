//! End-to-end tests of `hx dedup`. Every run works on directories inside a
//! fresh temporary directory, and its hash cache lives in another one: the
//! command deletes permanently and caches in the home directory.

use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use predicates::prelude::*;
use tempfile::TempDir;

struct Hx {
    config_home: TempDir,
    cache_home: TempDir,
}

impl Hx {
    fn new() -> Result<Self> {
        Ok(Self {
            config_home: tempfile::tempdir()?,
            cache_home: tempfile::tempdir()?,
        })
    }

    fn command(&self) -> Result<assert_cmd::Command> {
        let mut command = assert_cmd::Command::cargo_bin("hx")?;
        command
            .env("XDG_CONFIG_HOME", self.config_home.path())
            .env("XDG_CACHE_HOME", self.cache_home.path())
            .env_remove("HX_CONFIG");
        Ok(command)
    }

    fn dedup(&self, trees: &Trees, args: &[&str]) -> Result<assert_cmd::Command> {
        let mut command = self.command()?;
        command
            .arg("dedup")
            .arg("--duplicates")
            .arg(&trees.duplicates)
            .arg("--originals")
            .arg(&trees.originals)
            .args(args);
        Ok(command)
    }

    fn cache_file(&self) -> PathBuf {
        self.cache_home.path().join("hx").join("dedup-hashes.json")
    }
}

struct Trees {
    _temp_dir: TempDir,
    duplicates: PathBuf,
    originals: PathBuf,
}

fn trees() -> Result<Trees> {
    let tmp = tempfile::tempdir()?;
    let root = fs::canonicalize(tmp.path())?;
    let (duplicates, originals) = (root.join("duplicates"), root.join("originals"));
    write(&originals.join("2026/photo.jpg"), "photo bytes")?;
    write(&originals.join("notes.txt"), "some notes")?;
    write(&duplicates.join("import/IMG_0001.jpg"), "photo bytes")?;
    write(&duplicates.join("notes copy.txt"), "some notes")?;
    write(&duplicates.join("unique.txt"), "only here")?;
    Ok(Trees {
        _temp_dir: tmp,
        duplicates,
        originals,
    })
}

fn write(path: &Path, text: &str) -> Result<()> {
    fs::create_dir_all(path.parent().context("the path has a parent")?)?;
    fs::write(path, text)?;
    Ok(())
}

#[test]
fn dry_run_lists_and_changes_nothing() {
    let hx = Hx::new().unwrap();
    let t = trees().unwrap();
    hx.dedup(&t, &["--dry-run"])
        .unwrap()
        .assert()
        .success()
        .stdout(predicate::str::contains("SIZE  DUPLICATE"))
        .stdout(predicate::str::contains("import/IMG_0001.jpg"))
        .stdout(predicate::str::contains("2026/photo.jpg"))
        .stdout(predicate::str::contains("notes copy.txt"))
        .stdout(predicate::str::contains("unique.txt").not())
        .stdout(predicate::str::contains("Found 2 duplicates"))
        .stdout(predicate::str::ends_with("Dry run: nothing changed.\n"));
    assert!(t.duplicates.join("import/IMG_0001.jpg").exists());
    assert!(t.duplicates.join("notes copy.txt").exists());
}

#[test]
fn yes_deletes_duplicates_and_emptied_directories() {
    let hx = Hx::new().unwrap();
    let t = trees().unwrap();
    hx.dedup(&t, &["--yes"])
        .unwrap()
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Deleted 2 files (21 B); removed 1 empty directory.",
        ));
    assert!(!t.duplicates.join("import").exists());
    assert!(!t.duplicates.join("notes copy.txt").exists());
    assert_eq!(
        fs::read_to_string(t.duplicates.join("unique.txt")).unwrap(),
        "only here"
    );
    assert!(t.duplicates.is_dir());
    assert!(t.originals.join("2026/photo.jpg").exists());
    assert!(t.originals.join("notes.txt").exists());
}

#[cfg(unix)]
#[test]
fn symlink_mode_links_to_the_originals() {
    let hx = Hx::new().unwrap();
    let t = trees().unwrap();
    hx.dedup(&t, &["--mode", "symlink", "--yes"])
        .unwrap()
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Replaced 2 files with symlinks (21 B).",
        ));
    let duplicate = t.duplicates.join("import/IMG_0001.jpg");
    assert!(
        fs::symlink_metadata(&duplicate)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        fs::read_link(&duplicate).unwrap(),
        t.originals.join("2026/photo.jpg")
    );
    assert_eq!(fs::read_to_string(&duplicate).unwrap(), "photo bytes");
}

#[cfg(unix)]
#[test]
fn hardlink_mode_shares_the_file_and_is_idempotent() {
    use std::os::unix::fs::MetadataExt;
    let hx = Hx::new().unwrap();
    let t = trees().unwrap();
    hx.dedup(&t, &["--mode", "hardlink", "--yes"])
        .unwrap()
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Replaced 2 files with hardlinks (21 B).",
        ));
    let duplicate = fs::metadata(t.duplicates.join("notes copy.txt")).unwrap();
    let original = fs::metadata(t.originals.join("notes.txt")).unwrap();
    assert_eq!(duplicate.ino(), original.ino());
    hx.dedup(&t, &["--mode", "hardlink", "--yes"])
        .unwrap()
        .assert()
        .success()
        .stdout(predicate::str::contains("No duplicates found."))
        .stderr(predicate::str::contains(
            "note: left out 2 files already hard-linked to an original",
        ));
}

#[test]
fn hashes_are_cached_in_the_cache_home() {
    let hx = Hx::new().unwrap();
    let t = trees().unwrap();
    hx.dedup(&t, &["--dry-run"]).unwrap().assert().success();
    let text = fs::read_to_string(hx.cache_file()).unwrap();
    assert!(text.starts_with(r#"{"version":1,"#), "{text}");
    assert!(text.contains("notes copy.txt"), "{text}");
    assert!(!text.contains("unique.txt"), "{text}");
}

#[test]
fn a_broken_cache_is_a_warning() {
    let hx = Hx::new().unwrap();
    let t = trees().unwrap();
    write(&hx.cache_file(), "garbage").unwrap();
    hx.dedup(&t, &["--dry-run"])
        .unwrap()
        .assert()
        .success()
        .stderr(predicate::str::contains("warning: ignored the hash cache"))
        .stdout(predicate::str::contains("Found 2 duplicates"));
    hx.dedup(&t, &["--dry-run"])
        .unwrap()
        .assert()
        .success()
        .stderr(predicate::str::is_empty());
}

#[test]
fn unique_files_leave_nothing_to_do() {
    let hx = Hx::new().unwrap();
    let t = trees().unwrap();
    fs::remove_file(t.originals.join("notes.txt")).unwrap();
    fs::remove_file(t.originals.join("2026/photo.jpg")).unwrap();
    hx.dedup(&t, &["--yes"])
        .unwrap()
        .assert()
        .success()
        .stdout("No duplicates found.\n");
}

#[test]
fn outside_a_terminal_a_mode_flag_is_required() {
    let hx = Hx::new().unwrap();
    let t = trees().unwrap();
    hx.dedup(&t, &[])
        .unwrap()
        .assert()
        .code(2)
        .stderr(predicate::str::contains("not running in a terminal"));
    assert!(t.duplicates.join("notes copy.txt").exists());
}

#[test]
fn outside_a_terminal_both_directories_are_required() {
    let hx = Hx::new().unwrap();
    let t = trees().unwrap();
    hx.command()
        .unwrap()
        .args(["dedup", "--dry-run", "--originals"])
        .arg(&t.originals)
        .assert()
        .code(2)
        .stderr(predicate::str::contains(
            "pass --duplicates <DIR> and --originals <DIR>",
        ));
    hx.command()
        .unwrap()
        .args(["dedup", "--yes", "--duplicates"])
        .arg(&t.duplicates)
        .assert()
        .code(2);
    assert!(t.duplicates.join("notes copy.txt").exists());
}

#[test]
fn overlapping_directories_are_refused() {
    let hx = Hx::new().unwrap();
    let t = trees().unwrap();
    hx.command()
        .unwrap()
        .args(["dedup", "--yes", "--duplicates"])
        .arg(t.originals.join("2026"))
        .arg("--originals")
        .arg(&t.originals)
        .assert()
        .code(2)
        .stderr(predicate::str::contains("overlap"));
    hx.command()
        .unwrap()
        .args(["dedup", "--yes", "--duplicates"])
        .arg(&t.duplicates)
        .arg("--originals")
        .arg(t.duplicates.join("import"))
        .assert()
        .code(2);
    assert!(t.originals.join("2026/photo.jpg").exists());
    assert!(t.duplicates.join("import/IMG_0001.jpg").exists());
}

#[test]
fn a_missing_directory_is_a_runtime_error() {
    let hx = Hx::new().unwrap();
    let t = trees().unwrap();
    hx.command()
        .unwrap()
        .args(["dedup", "--dry-run", "--duplicates"])
        .arg(t.duplicates.join("missing"))
        .arg("--originals")
        .arg(&t.originals)
        .assert()
        .code(1)
        .stderr(predicate::str::contains("error: cannot scan"));
}

#[test]
fn unknown_mode_is_a_usage_error() {
    let hx = Hx::new().unwrap();
    let t = trees().unwrap();
    hx.dedup(&t, &["--mode", "copy", "--dry-run"])
        .unwrap()
        .assert()
        .code(2)
        .stderr(predicate::str::contains(
            "expected one of delete, symlink, hardlink",
        ));
}

#[test]
fn min_size_and_hidden_change_what_is_compared() {
    let hx = Hx::new().unwrap();
    let t = trees().unwrap();
    write(&t.originals.join(".config/x"), "hidden twin").unwrap();
    write(&t.duplicates.join(".config/x"), "hidden twin").unwrap();
    hx.dedup(&t, &["--dry-run", "--min-size", "11"])
        .unwrap()
        .assert()
        .success()
        .stdout(predicate::str::contains("Found 1 duplicate (11 B)."));
    hx.dedup(&t, &["--dry-run", "--hidden"])
        .unwrap()
        .assert()
        .success()
        .stdout(predicate::str::contains("Found 3 duplicates"));
}

fn json(output: &[u8]) -> serde_json::Value {
    serde_json::from_slice(output).expect("stdout is one JSON object")
}

#[test]
fn json_lists_what_a_dry_run_would_delete() {
    let hx = Hx::new().unwrap();
    let t = trees().unwrap();
    let output = hx
        .dedup(&t, &["--dry-run", "--json"])
        .unwrap()
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stderr, b"");
    let report = json(&output.stdout);
    assert_eq!(report["schema_version"], 1);
    assert_eq!(report["dry_run"], true);
    assert_eq!(report["mode"], "delete");
    assert_eq!(report["duplicates"], t.duplicates.to_str().unwrap());
    assert_eq!(report["originals"][0], t.originals.to_str().unwrap());
    assert_eq!(report["cache"], hx.cache_file().to_str().unwrap());
    let files = report["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(
        files[0]["path"],
        t.duplicates.join("import/IMG_0001.jpg").to_str().unwrap()
    );
    assert_eq!(
        files[0]["original"],
        t.originals.join("2026/photo.jpg").to_str().unwrap()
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
fn json_reports_what_was_done() {
    let hx = Hx::new().unwrap();
    let t = trees().unwrap();
    hx.dedup(&t, &["--dry-run", "--json"])
        .unwrap()
        .assert()
        .success();
    let output = hx
        .dedup(&t, &["--yes", "--json", "--mode", "hardlink"])
        .unwrap()
        .output()
        .unwrap();
    assert!(output.status.success());
    let report = json(&output.stdout);
    assert_eq!(report["dry_run"], false);
    assert_eq!(report["files"][1]["status"], "hardlinked");
    assert_eq!(report["summary"]["hashed"], 0);
    assert_eq!(report["summary"]["cache_hits"], 4);
    assert_eq!(report["summary"]["done"], 2);
}

#[test]
fn json_needs_a_mode_flag_and_both_directories() {
    let hx = Hx::new().unwrap();
    let t = trees().unwrap();
    hx.dedup(&t, &["--json"])
        .unwrap()
        .assert()
        .code(2)
        .stderr(predicate::str::contains(
            "--json requires --dry-run or --yes",
        ));
    hx.command()
        .unwrap()
        .args(["dedup", "--json", "--dry-run"])
        .assert()
        .code(2)
        .stdout(predicate::str::is_empty());
}

fn single_tree() -> Result<(TempDir, PathBuf)> {
    let tmp = tempfile::tempdir()?;
    let root = fs::canonicalize(tmp.path())?.join("photos");
    for (name, text, unix_secs) in [
        ("photo.jpg", "photo bytes", 300),
        ("photo copy.jpg", "photo bytes", 100),
        ("backup/photo.jpg", "photo bytes", 200),
        ("a.txt", "some notes", 200),
        ("b.txt", "some notes", 100),
        ("unique.txt", "only here!", 100),
    ] {
        let path = root.join(name);
        write(&path, text)?;
        fs::File::options()
            .write(true)
            .open(&path)?
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(unix_secs))?;
    }
    Ok((tmp, root))
}

fn dedup_single(hx: &Hx, root: &Path, args: &[&str]) -> Result<assert_cmd::Command> {
    let mut command = hx.command()?;
    command.arg("dedup").arg(root).args(args);
    Ok(command)
}

#[test]
fn single_directory_keeps_the_shortest_path_then_the_oldest() {
    let hx = Hx::new().unwrap();
    let (_tmp, root) = single_tree().unwrap();
    dedup_single(&hx, &root, &["--yes"])
        .unwrap()
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Deleted 3 files (32 B); removed 1 empty directory.",
        ));
    for kept in ["photo.jpg", "b.txt", "unique.txt"] {
        assert!(root.join(kept).is_file(), "{kept}");
    }
    for gone in ["photo copy.jpg", "backup", "a.txt"] {
        assert!(!root.join(gone).exists(), "{gone}");
    }
    dedup_single(&hx, &root, &["--yes"])
        .unwrap()
        .assert()
        .success()
        .stdout("No duplicates found.\n");
}

#[test]
fn single_directory_dry_run_changes_nothing() {
    let hx = Hx::new().unwrap();
    let (_tmp, root) = single_tree().unwrap();
    dedup_single(&hx, &root, &["--dry-run"])
        .unwrap()
        .assert()
        .success()
        .stdout(predicate::str::contains("Found 3 duplicates (32 B)."))
        .stdout(predicate::str::ends_with("Dry run: nothing changed.\n"));
    for name in ["photo.jpg", "photo copy.jpg", "backup/photo.jpg", "a.txt"] {
        assert!(root.join(name).is_file(), "{name}");
    }
}

#[cfg(unix)]
#[test]
fn single_directory_symlinks_to_the_file_that_stays() {
    let hx = Hx::new().unwrap();
    let (_tmp, root) = single_tree().unwrap();
    dedup_single(&hx, &root, &["--mode", "symlink", "--yes"])
        .unwrap()
        .assert()
        .success();
    for name in ["photo copy.jpg", "backup/photo.jpg"] {
        assert_eq!(
            fs::read_link(root.join(name)).unwrap(),
            root.join("photo.jpg")
        );
    }
    assert!(
        fs::symlink_metadata(root.join("photo.jpg"))
            .unwrap()
            .is_file()
    );
}

#[test]
fn single_directory_json_names_it_on_both_sides() {
    let hx = Hx::new().unwrap();
    let (_tmp, root) = single_tree().unwrap();
    let output = dedup_single(&hx, &root, &["--dry-run", "--json"])
        .unwrap()
        .output()
        .unwrap();
    assert!(output.status.success());
    let report = json(&output.stdout);
    assert_eq!(report["duplicates"], root.to_str().unwrap());
    assert_eq!(
        report["originals"],
        serde_json::json!([root.to_str().unwrap()])
    );
    assert_eq!(
        report["files"][0]["path"],
        root.join("a.txt").to_str().unwrap()
    );
    assert_eq!(
        report["files"][0]["original"],
        root.join("b.txt").to_str().unwrap()
    );
    assert_eq!(report["summary"]["duplicate_files"], 6);
    assert_eq!(report["summary"]["original_files"], 6);
    assert_eq!(report["summary"]["found"], 3);
}

#[test]
fn single_directory_excludes_the_other_flags() {
    let hx = Hx::new().unwrap();
    let (_tmp, root) = single_tree().unwrap();
    for flag in ["--duplicates", "--originals"] {
        dedup_single(&hx, &root, &["--yes", flag])
            .unwrap()
            .arg(&root)
            .assert()
            .code(2)
            .stderr(predicate::str::contains("cannot be used with"));
    }
    assert!(root.join("photo copy.jpg").exists());
}

#[test]
fn agents_help_prints_only_the_dedup_section() {
    let hx = Hx::new().unwrap();
    hx.command()
        .unwrap()
        .args(["dedup", "--agents-help"])
        .assert()
        .success()
        .stdout(predicate::str::starts_with("## hx dedup\n"));
}
