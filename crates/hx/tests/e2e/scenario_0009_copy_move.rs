//! End-to-end tests of `hx copy` and `hx move`, on files inside a fresh
//! temporary directory.

use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};

use predicates::prelude::*;
use tempfile::TempDir;

struct Hx {
    config_home: TempDir,
    work_dir: TempDir,
}

impl Hx {
    fn new(files: &[(&str, &[u8])]) -> Result<Self> {
        let hx = Self {
            config_home: tempfile::tempdir()?,
            work_dir: tempfile::tempdir()?,
        };
        for (path, content) in files {
            let path = hx.path(path);
            fs::create_dir_all(path.parent().context("the path has a parent")?)?;
            fs::write(path, content)?;
        }
        Ok(hx)
    }

    fn with_photos() -> Result<Self> {
        Self::new(&[
            ("in/a/IMG_1.JPG", &photo("2023:12:31 23:30:00")),
            ("in/b/IMG_1.JPG", &photo("2023:12:31 08:00:00")),
            ("in/IMG-20220704-WA0003.jpg", b"chat"),
            ("in/.hidden", b"hidden"),
        ])
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.work_dir.path().join(relative)
    }

    fn command(&self, args: &[&str]) -> Result<assert_cmd::Command> {
        let mut command = assert_cmd::Command::cargo_bin("hx")?;
        command
            .current_dir(self.work_dir.path())
            .env("XDG_CONFIG_HOME", self.config_home.path())
            .env("TZ", "UTC")
            .env_remove("HX_CONFIG")
            .args(args);
        Ok(command)
    }

    fn report(&self, args: &[&str]) -> Result<serde_json::Value> {
        let output = self.command(args)?.output()?;
        Ok(serde_json::from_slice(&output.stdout)?)
    }
}

fn photo(date: &str) -> Vec<u8> {
    let mut tiff = b"II*\0\x08\0\0\0".to_vec();
    tiff.extend(b"\x01\0\x69\x87\x04\0\x01\0\0\0\x1a\0\0\0\0\0\0\0");
    tiff.extend(b"\x01\0\x03\x90\x02\0\x14\0\0\0\x2c\0\0\0\0\0\0\0");
    tiff.extend(date.as_bytes());
    tiff.resize(200, 0);
    let mut bytes = b"\xff\xd8\xff\xe1\x00\xd0Exif\0\0".to_vec();
    bytes.extend(tiff);
    bytes.extend(b"\xff\xd9");
    bytes
}

fn files(dir: &Path) -> Result<Vec<String>> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(next) = stack.pop() {
        for entry in fs::read_dir(next)? {
            let path = entry?.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                found.push(path.strip_prefix(dir)?.display().to_string());
            }
        }
    }
    found.sort();
    Ok(found)
}

const SORT: [&str; 2] = ["--format-dir", "%YYYY/%YYYY-%MM"];
const SORTED: [&str; 3] = [
    "2022/2022-07/IMG-20220704-WA0003.jpg",
    "2023/2023-12/IMG_1-1.JPG",
    "2023/2023-12/IMG_1.JPG",
];

#[test]
fn copy_sorts_photos_by_date_and_can_be_repeated() {
    let hx = Hx::with_photos().unwrap();
    let args = ["copy", SORT[0], SORT[1], "in", "out"];
    hx.command(&args)
        .unwrap()
        .assert()
        .success()
        .stdout(predicate::str::starts_with("Copied 3 files ("))
        .stderr("note: left out 1 hidden entry; --hidden includes them\n");
    assert_eq!(files(&hx.path("out")).unwrap(), SORTED);
    assert_eq!(files(&hx.path("in")).unwrap().len(), 4);
    hx.command(&args)
        .unwrap()
        .assert()
        .success()
        .stdout("Copied 0 files (0 B); 3 skipped (already there).\n");
    assert_eq!(files(&hx.path("out")).unwrap(), SORTED);
}

#[test]
fn move_sorts_photos_and_leaves_what_is_there_already() {
    let hx = Hx::with_photos().unwrap();
    fs::create_dir_all(hx.path("out/2022/2022-07")).unwrap();
    fs::write(hx.path("out").join(SORTED[0]), "chat").unwrap();
    hx.command(&["move", SORT[0], SORT[1], "in", "out"])
        .unwrap()
        .assert()
        .success()
        .stdout(predicate::str::contains("; 1 skipped (already there)."));
    assert_eq!(files(&hx.path("out")).unwrap(), SORTED);
    assert_eq!(
        files(&hx.path("in")).unwrap(),
        [".hidden", "IMG-20220704-WA0003.jpg"]
    );
    assert!(!hx.path("in/a").exists());
}

#[test]
fn a_dry_run_shows_targets_and_changes_nothing() {
    let hx = Hx::with_photos().unwrap();
    hx.command(&["move", "--dry-run", SORT[0], SORT[1], "in", "out"])
        .unwrap()
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "move    2023-12-31 23:30:00  metadata   in/a/IMG_1.JPG",
        ))
        .stdout(predicate::str::contains("out/2023/2023-12/IMG_1-1.JPG\n"))
        .stdout(predicate::str::ends_with("Dry run: nothing changed.\n"));
    assert!(!hx.path("out").exists());
    assert_eq!(files(&hx.path("in")).unwrap().len(), 4);
}

#[test]
fn names_are_built_from_a_format() {
    let hx = Hx::with_photos().unwrap();
    hx.command(&[
        "copy",
        "--format-filename",
        "%YYYY%MM%DD-%HH%mm",
        "in",
        "out",
    ])
    .unwrap()
    .assert()
    .success();
    assert_eq!(
        files(&hx.path("out")).unwrap(),
        [
            "20220704-0000.jpg",
            "a/20231231-2330.JPG",
            "b/20231231-0800.JPG"
        ]
    );
}

#[test]
fn without_a_format_copy_is_like_cp() {
    let hx = Hx::with_photos().unwrap();
    hx.command(&["copy", "in", "out"])
        .unwrap()
        .assert()
        .success()
        .stderr("");
    assert_eq!(
        files(&hx.path("out")).unwrap(),
        files(&hx.path("in")).unwrap()
    );
    hx.command(&["copy", "in/.hidden", "in/a/IMG_1.JPG", "out/b"])
        .unwrap()
        .assert()
        .success();
    assert_eq!(
        files(&hx.path("out/b")).unwrap(),
        [".hidden", "IMG_1-1.JPG", "IMG_1.JPG"]
    );
}

#[test]
fn without_a_format_move_is_like_mv() {
    let hx = Hx::with_photos().unwrap();
    hx.command(&["move", "in", "out"])
        .unwrap()
        .assert()
        .success()
        .stdout("Moved 1 directory.\n");
    assert!(!hx.path("in").exists());
    assert_eq!(files(&hx.path("out")).unwrap().len(), 4);
}

#[test]
fn a_file_is_never_overwritten() {
    let hx = Hx::new(&[("a.txt", b"new"), ("b.txt", b"old")]).unwrap();
    hx.command(&["move", "a.txt", "b.txt"])
        .unwrap()
        .assert()
        .success();
    assert_eq!(fs::read(hx.path("b.txt")).unwrap(), b"old");
    assert_eq!(fs::read(hx.path("b-1.txt")).unwrap(), b"new");
}

#[test]
fn a_format_with_a_mistake_is_a_usage_error() {
    let hx = Hx::with_photos().unwrap();
    for (flag, format, message) in [
        ("--format-dir", "%YYYY-%mm", "%mm needs %HH"),
        ("--format-dir", "%Y", "unknown token"),
        ("--format-dir", "../%YYYY", "relative path"),
        ("--format-filename", "%YYYY/%name", "cannot contain"),
    ] {
        hx.command(&["copy", flag, format, "in", "out"])
            .unwrap()
            .assert()
            .code(2)
            .stderr(predicate::str::contains(message));
    }
    assert!(!hx.path("out").exists());
}

#[test]
fn paths_that_do_not_fit_are_runtime_errors() {
    let hx = Hx::with_photos().unwrap();
    for (args, message) in [
        (["copy", "missing", "out"], "cannot read"),
        (["copy", "in", "in/new"], "is inside"),
        (["move", "in/a", "in/.hidden"], "is not a directory"),
        (["move", "in/a", "no/such"], "as the destination"),
    ] {
        hx.command(&args)
            .unwrap()
            .assert()
            .code(1)
            .stderr(predicate::str::contains(message));
    }
    assert_eq!(files(&hx.path("in")).unwrap().len(), 4);
}

#[test]
fn json_reports_every_item() {
    let hx = Hx::with_photos().unwrap();
    let args = ["copy", "--json", SORT[0], SORT[1], "in", "out"];
    let planned = hx.report(&[&args[..], &["--dry-run"]].concat()).unwrap();
    assert_eq!(planned["dry_run"], true);
    assert_eq!(planned["items"][1]["status"], "would_copy");
    let report = hx.report(&args).unwrap();
    assert_eq!(report["schema_version"], 1);
    assert_eq!(report["action"], "copy");
    let item = &report["items"][1];
    assert_eq!(item["status"], "copied");
    assert_eq!(item["date"], "2023-12-31T23:30:00");
    assert_eq!(item["date_source"], "metadata");
    assert!(
        item["target"]
            .as_str()
            .unwrap()
            .ends_with("out/2023/2023-12/IMG_1.JPG")
    );
    assert_eq!(report["items"][0]["date_source"], "file_name");
    assert_eq!(report["summary"]["files"], 3);
    assert_eq!(report["summary"]["hidden_left_out"], 1);
}

#[test]
fn agents_help_is_one_section_for_both() {
    let hx = Hx::new(&[]).unwrap();
    for name in ["copy", "move"] {
        hx.command(&[name, "--agents-help"])
            .unwrap()
            .assert()
            .success()
            .stdout(predicate::str::starts_with("## hx copy and hx move\n"));
    }
}
