use std::path::PathBuf;
use std::time::SystemTime;

use hx_clean::{ScannedFile, Skipped, Warning};
use serde::Serialize;

use crate::commands::clean::report::{
    Outcome, SkippedEntry, Status, Summary, WarningEntry, age_days, path_text, unix_seconds,
};

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema_version: u32,
    pub dry_run: bool,
    pub roots: Vec<String>,
    pub git_available: bool,
    pub files: Vec<FileEntry>,
    pub skipped: Vec<SkippedEntry>,
    pub warnings: Vec<WarningEntry>,
    pub summary: Summary,
}

#[derive(Debug, Serialize)]
pub struct FileEntry {
    pub path: String,
    pub size_bytes: u64,
    pub last_modified_unix: Option<u64>,
    pub age_days: Option<u64>,
    pub status: Status,
    pub error: Option<String>,
}

/// Everything the report is built from.
pub struct ReportInput<'a> {
    pub dry_run: bool,
    pub roots: &'a [PathBuf],
    pub git_missing: bool,
    /// Sorted as listed; `outcomes[i]` belongs to `files[i]`.
    pub files: &'a [ScannedFile],
    pub outcomes: &'a [Outcome],
    pub skipped: &'a [Skipped],
    pub warnings: &'a [Warning],
    pub now: SystemTime,
}

impl Report {
    pub fn new(input: &ReportInput) -> Self {
        let mut summary = Summary::default();
        let files = input
            .files
            .iter()
            .zip(input.outcomes)
            .map(|(file, outcome)| {
                let (status, error) = summary.add(file.size_bytes, outcome);
                FileEntry {
                    path: path_text(&file.path),
                    size_bytes: file.size_bytes,
                    last_modified_unix: file.last_modified.and_then(unix_seconds),
                    age_days: file.last_modified.map(|time| age_days(time, input.now)),
                    status,
                    error,
                }
            })
            .collect();
        Self {
            schema_version: 1,
            dry_run: input.dry_run,
            roots: input.roots.iter().map(|root| path_text(root)).collect(),
            git_available: !input.git_missing,
            files,
            skipped: input.skipped.iter().map(SkippedEntry::new).collect(),
            warnings: input.warnings.iter().map(WarningEntry::new).collect(),
            summary,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hx_clean::SkipReason;
    use serde_json::json;
    use std::time::Duration;

    #[test]
    fn the_report_has_the_documented_keys() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_hours(500_000);
        let file = |path: &str, size_bytes, last_modified| ScannedFile {
            path: PathBuf::from(path),
            size_bytes,
            last_modified,
        };
        let files = [
            file("/s/a.mov", 300, Some(now - Duration::from_hours(48))),
            file("/s/b.jpg", 200, None),
        ];
        let report = Report::new(&ReportInput {
            dry_run: false,
            roots: &[PathBuf::from("/s")],
            git_missing: false,
            files: &files,
            outcomes: &[
                Outcome::Deleted,
                Outcome::Failed("Permission denied".into()),
            ],
            skipped: &[Skipped {
                path: PathBuf::from("/s/repo/x"),
                reason: SkipReason::GitTracked,
            }],
            warnings: &[Warning {
                path: PathBuf::from("/s/locked"),
                message: "Input/output error (os error 5)".into(),
            }],
            now,
        });
        assert_eq!(
            serde_json::to_value(&report).unwrap(),
            json!({
                "schema_version": 1,
                "dry_run": false,
                "roots": ["/s"],
                "git_available": true,
                "files": [
                    {
                        "path": "/s/a.mov",
                        "size_bytes": 300,
                        "last_modified_unix": 1_800_000_000 - 2 * 86_400,
                        "age_days": 2,
                        "status": "deleted",
                        "error": null
                    },
                    {
                        "path": "/s/b.jpg",
                        "size_bytes": 200,
                        "last_modified_unix": null,
                        "age_days": null,
                        "status": "failed",
                        "error": "Permission denied"
                    }
                ],
                "skipped": [
                    { "path": "/s/repo/x", "reason": "git_tracked", "detail": null }
                ],
                "warnings": [
                    { "path": "/s/locked", "message": "Input/output error (os error 5)" }
                ],
                "summary": {
                    "found": 2,
                    "found_bytes": 500,
                    "deleted": 1,
                    "deleted_bytes": 300,
                    "failed": 1
                }
            })
        );
    }
}
