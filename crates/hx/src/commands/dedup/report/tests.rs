use super::*;
use serde_json::{Value, json};
use std::path::PathBuf;

fn found_match(duplicate: &str, original: &str, size: u64) -> Match {
    Match {
        duplicate: PathBuf::from(duplicate),
        original: PathBuf::from(original),
        size_bytes: size,
    }
}

#[test]
fn summary_counts_outcomes() {
    let matches = [
        found_match("/d/a", "/o/a", 300),
        found_match("/d/b", "/o/b", 200),
        found_match("/d/c", "/o/c", 100),
    ];
    let outcomes = [
        Outcome::Done,
        Outcome::Failed("Permission denied".into()),
        Outcome::Planned,
    ];
    assert_eq!(
        Summary::new(&matches, &outcomes),
        Summary {
            found: 3,
            found_bytes: 600,
            done: 1,
            done_bytes: 300,
            failed: 1,
            ..Default::default()
        }
    );
    assert_eq!(Summary::new(&[], &[]), Summary::default());
}

#[test]
fn every_status_has_a_name() {
    let failed = Outcome::Failed(String::new());
    let names: Vec<&str> = Mode::ALL
        .into_iter()
        .flat_map(|mode| [Outcome::Planned, Outcome::Done].map(|o| status_name(mode, &o)))
        .collect();
    assert_eq!(
        names,
        [
            "would_delete",
            "deleted",
            "would_symlink",
            "symlinked",
            "would_hardlink",
            "hardlinked"
        ]
    );
    assert_eq!(status_name(Mode::Symlink, &failed), "failed");
}

#[test]
fn the_report_has_the_documented_keys() {
    let found = Found {
        matches: vec![
            found_match("/d/a.jpg", "/o/2026/a.jpg", 300),
            found_match("/d/b.txt", "/o/b.txt", 200),
        ],
        warnings: vec![Warning {
            path: PathBuf::from("/o/locked"),
            message: "Permission denied (os error 13)".into(),
        }],
        duplicate_files: 5,
        original_files: 9,
        hashed: 3,
        cache_hits: 4,
        already_linked: 1,
        cache_error: None,
    };
    let outcomes = [
        Outcome::Done,
        Outcome::Failed("content differs from the original /o/b.txt".into()),
    ];
    let report = Report::new(&ReportInput {
        dry_run: false,
        mode: Mode::Delete,
        dirs: &Dirs::Separate {
            duplicates: PathBuf::from("/d"),
            originals: vec![PathBuf::from("/o")],
        },
        cache: Some(Path::new("/home/u/.cache/hx/dedup-hashes.json")),
        found: &found,
        outcomes: &outcomes,
        removed_dirs: 2,
    });
    let value: Value = serde_json::to_value(&report).unwrap();
    assert_eq!(
        value,
        json!({
            "schema_version": 1,
            "dry_run": false,
            "mode": "delete",
            "duplicates": "/d",
            "originals": ["/o"],
            "cache": "/home/u/.cache/hx/dedup-hashes.json",
            "files": [
                {
                    "path": "/d/a.jpg",
                    "original": "/o/2026/a.jpg",
                    "size_bytes": 300,
                    "status": "deleted",
                    "error": null
                },
                {
                    "path": "/d/b.txt",
                    "original": "/o/b.txt",
                    "size_bytes": 200,
                    "status": "failed",
                    "error": "content differs from the original /o/b.txt"
                }
            ],
            "warnings": [
                { "path": "/o/locked", "message": "Permission denied (os error 13)" }
            ],
            "summary": {
                "duplicate_files": 5,
                "original_files": 9,
                "hashed": 3,
                "cache_hits": 4,
                "already_linked": 1,
                "found": 2,
                "found_bytes": 500,
                "done": 1,
                "done_bytes": 300,
                "failed": 1,
                "removed_dirs": 2
            }
        })
    );
}

#[test]
fn a_dry_run_without_a_cache_is_reported() {
    let found = Found {
        matches: vec![found_match("/d/a", "/o/a", 1)],
        ..Default::default()
    };
    let report = Report::new(&ReportInput {
        dry_run: true,
        mode: Mode::Hardlink,
        dirs: &Dirs::Separate {
            duplicates: PathBuf::from("/d"),
            originals: vec![PathBuf::from("/o1"), PathBuf::from("/o2")],
        },
        cache: None,
        found: &found,
        outcomes: &[Outcome::Planned],
        removed_dirs: 0,
    });
    let value = serde_json::to_value(&report).unwrap();
    assert_eq!(value["dry_run"], true);
    assert_eq!(value["mode"], "hardlink");
    assert_eq!(value["cache"], Value::Null);
    assert_eq!(value["originals"], json!(["/o1", "/o2"]));
    assert_eq!(value["files"][0]["status"], "would_hardlink");
    assert_eq!(value["summary"]["done"], 0);
}
