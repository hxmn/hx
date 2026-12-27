use std::path::{Path, PathBuf};

use hx_dedup::{Found, Match, Mode, Warning};
use serde::Serialize;

/// What happened to one listed duplicate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Dry run, or not selected.
    Planned,
    Done,
    Failed(String),
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub duplicate_files: usize,
    pub original_files: usize,
    pub hashed: usize,
    pub cache_hits: usize,
    pub already_linked: usize,
    pub found: usize,
    pub found_bytes: u64,
    pub done: usize,
    pub done_bytes: u64,
    pub failed: usize,
    pub removed_dirs: usize,
}

impl Summary {
    /// Counts the outcomes only. `outcomes[i]` belongs to `matches[i]`.
    pub fn new(matches: &[Match], outcomes: &[Outcome]) -> Self {
        let mut summary = Summary::default();
        for (m, outcome) in matches.iter().zip(outcomes) {
            summary.found += 1;
            summary.found_bytes += m.size_bytes;
            match outcome {
                Outcome::Planned => {}
                Outcome::Done => {
                    summary.done += 1;
                    summary.done_bytes += m.size_bytes;
                }
                Outcome::Failed(_) => summary.failed += 1,
            }
        }
        summary
    }
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema_version: u32,
    pub dry_run: bool,
    pub mode: &'static str,
    pub duplicates: String,
    pub originals: Vec<String>,
    pub cache: Option<String>,
    pub files: Vec<FileEntry>,
    pub warnings: Vec<WarningEntry>,
    pub summary: Summary,
}

#[derive(Debug, Serialize)]
pub struct FileEntry {
    pub path: String,
    pub original: String,
    pub size_bytes: u64,
    pub status: &'static str,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct WarningEntry {
    pub path: String,
    pub message: String,
}

/// Everything the report is built from.
pub struct ReportInput<'a> {
    pub dry_run: bool,
    pub mode: Mode,
    pub duplicates: &'a Path,
    pub originals: &'a [PathBuf],
    pub cache: Option<&'a Path>,
    pub found: &'a Found,
    /// `outcomes[i]` belongs to `found.matches[i]`.
    pub outcomes: &'a [Outcome],
    pub removed_dirs: usize,
}

impl Report {
    pub fn new(input: &ReportInput) -> Self {
        let found = input.found;
        let files = found
            .matches
            .iter()
            .zip(input.outcomes)
            .map(|(m, outcome)| FileEntry {
                path: path_text(&m.duplicate),
                original: path_text(&m.original),
                size_bytes: m.size_bytes,
                status: status_name(input.mode, outcome),
                error: match outcome {
                    Outcome::Failed(message) => Some(message.clone()),
                    _ => None,
                },
            })
            .collect();
        Self {
            schema_version: 1,
            dry_run: input.dry_run,
            mode: input.mode.name(),
            duplicates: path_text(input.duplicates),
            originals: input.originals.iter().map(|dir| path_text(dir)).collect(),
            cache: input.cache.map(path_text),
            files,
            warnings: found.warnings.iter().map(warning_entry).collect(),
            summary: Summary {
                duplicate_files: found.duplicate_files,
                original_files: found.original_files,
                hashed: found.hashed,
                cache_hits: found.cache_hits,
                already_linked: found.already_linked,
                removed_dirs: input.removed_dirs,
                ..Summary::new(&found.matches, input.outcomes)
            },
        }
    }
}

fn status_name(mode: Mode, outcome: &Outcome) -> &'static str {
    match (outcome, mode) {
        (Outcome::Failed(_), _) => "failed",
        (Outcome::Planned, Mode::Delete) => "would_delete",
        (Outcome::Planned, Mode::Symlink) => "would_symlink",
        (Outcome::Planned, Mode::Hardlink) => "would_hardlink",
        (Outcome::Done, Mode::Delete) => "deleted",
        (Outcome::Done, Mode::Symlink) => "symlinked",
        (Outcome::Done, Mode::Hardlink) => "hardlinked",
    }
}

fn warning_entry(warning: &Warning) -> WarningEntry {
    WarningEntry {
        path: path_text(&warning.path),
        message: warning.message.clone(),
    }
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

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
            duplicates: Path::new("/d"),
            originals: &[PathBuf::from("/o")],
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
            duplicates: Path::new("/d"),
            originals: &[PathBuf::from("/o1"), PathBuf::from("/o2")],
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
}
