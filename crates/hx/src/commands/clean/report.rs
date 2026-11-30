//! The `--json` report of `hx clean` (plan 4.6, schema version 1).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use hx_clean::{Artifact, ScanWarning, SkipReason, Skipped};
use serde::Serialize;

/// What happened to one listed artifact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    WouldDelete,
    Deleted,
    Failed(String),
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema_version: u32,
    pub dry_run: bool,
    pub roots: Vec<String>,
    pub git_available: bool,
    pub artifacts: Vec<ArtifactEntry>,
    pub skipped: Vec<SkippedEntry>,
    pub warnings: Vec<WarningEntry>,
    pub summary: Summary,
}

#[derive(Debug, Serialize)]
pub struct ArtifactEntry {
    pub path: String,
    pub project: String,
    pub dir: String,
    pub rule: String,
    pub size_bytes: u64,
    pub last_modified_unix: Option<u64>,
    pub age_days: Option<u64>,
    pub status: Status,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    WouldDelete,
    Deleted,
    Failed,
}

#[derive(Debug, Serialize)]
pub struct SkippedEntry {
    pub path: String,
    pub reason: &'static str,
    pub detail: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct WarningEntry {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Default, Serialize)]
pub struct Summary {
    pub found: usize,
    pub found_bytes: u64,
    pub deleted: usize,
    pub deleted_bytes: u64,
    pub failed: usize,
}

/// Everything the report is built from.
pub struct ReportInput<'a> {
    pub dry_run: bool,
    pub roots: &'a [PathBuf],
    pub git_missing: bool,
    /// Sorted as listed; `outcomes[i]` belongs to `artifacts[i]`.
    pub artifacts: &'a [Artifact],
    pub outcomes: &'a [Outcome],
    pub skipped: &'a [Skipped],
    pub warnings: &'a [ScanWarning],
    pub now: SystemTime,
}

impl Report {
    pub fn new(input: &ReportInput) -> Self {
        let mut summary = Summary::default();
        let artifacts = input
            .artifacts
            .iter()
            .zip(input.outcomes)
            .map(|(artifact, outcome)| {
                summary.found += 1;
                summary.found_bytes += artifact.size_bytes;
                let (status, error) = match outcome {
                    Outcome::WouldDelete => (Status::WouldDelete, None),
                    Outcome::Deleted => {
                        summary.deleted += 1;
                        summary.deleted_bytes += artifact.size_bytes;
                        (Status::Deleted, None)
                    }
                    Outcome::Failed(message) => {
                        summary.failed += 1;
                        (Status::Failed, Some(message.clone()))
                    }
                };
                ArtifactEntry {
                    path: text(&artifact.path),
                    project: text(&artifact.project),
                    dir: artifact.dir_name.clone(),
                    rule: artifact.rule.clone(),
                    size_bytes: artifact.size_bytes,
                    last_modified_unix: artifact.last_modified.and_then(unix_seconds),
                    age_days: artifact.last_modified.map(|time| age_days(time, input.now)),
                    status,
                    error,
                }
            })
            .collect();
        Self {
            schema_version: 1,
            dry_run: input.dry_run,
            roots: input.roots.iter().map(|root| text(root)).collect(),
            git_available: !input.git_missing,
            artifacts,
            skipped: input
                .skipped
                .iter()
                .map(|skip| {
                    let (reason, detail) = match &skip.reason {
                        SkipReason::GitTracked => ("git_tracked", None),
                        SkipReason::GitCheckFailed(detail) => {
                            ("git_check_failed", Some(detail.clone()))
                        }
                    };
                    SkippedEntry {
                        path: text(&skip.artifact.path),
                        reason,
                        detail,
                    }
                })
                .collect(),
            warnings: input
                .warnings
                .iter()
                .map(|warning| WarningEntry {
                    path: text(&warning.path),
                    message: warning.message.clone(),
                })
                .collect(),
            summary,
        }
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn unix_seconds(time: SystemTime) -> Option<u64> {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

/// Whole days; a time in the future counts as age zero.
fn age_days(time: SystemTime, now: SystemTime) -> u64 {
    now.duration_since(time).unwrap_or(Duration::ZERO).as_secs() / 86_400
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const DAY: Duration = Duration::from_secs(86_400);

    fn artifact(path: &str, rule: &str, size: u64, modified: Option<SystemTime>) -> Artifact {
        let path = PathBuf::from(path);
        Artifact {
            dir_name: path.file_name().unwrap().to_string_lossy().into_owned(),
            project: path.parent().unwrap().to_path_buf(),
            path,
            rule: rule.into(),
            last_modified: modified,
            size_bytes: size,
        }
    }

    #[test]
    fn report_serializes_expected_shape() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let artifacts = [
            artifact("/s/foo/target", "rust", 300, Some(now - 371 * DAY)),
            artifact("/s/web/node_modules", "node", 200, None),
        ];
        let outcomes = [
            Outcome::Deleted,
            Outcome::Failed("Permission denied".into()),
        ];
        let skipped = [Skipped {
            artifact: artifact("/s/legacy/build", "gradle", 0, None),
            reason: SkipReason::GitTracked,
        }];
        let warnings = [ScanWarning {
            path: PathBuf::from("/s/locked"),
            message: "Permission denied (os error 13)".into(),
        }];
        let roots = [PathBuf::from("/s")];
        let report = Report::new(&ReportInput {
            dry_run: false,
            roots: &roots,
            git_missing: false,
            artifacts: &artifacts,
            outcomes: &outcomes,
            skipped: &skipped,
            warnings: &warnings,
            now,
        });
        let value: Value = serde_json::to_value(&report).unwrap();
        assert_eq!(
            value,
            json!({
                "schema_version": 1,
                "dry_run": false,
                "roots": ["/s"],
                "git_available": true,
                "artifacts": [
                    {
                        "path": "/s/foo/target",
                        "project": "/s/foo",
                        "dir": "target",
                        "rule": "rust",
                        "size_bytes": 300,
                        "last_modified_unix": 1_800_000_000 - 371 * 86_400,
                        "age_days": 371,
                        "status": "deleted",
                        "error": null
                    },
                    {
                        "path": "/s/web/node_modules",
                        "project": "/s/web",
                        "dir": "node_modules",
                        "rule": "node",
                        "size_bytes": 200,
                        "last_modified_unix": null,
                        "age_days": null,
                        "status": "failed",
                        "error": "Permission denied"
                    }
                ],
                "skipped": [
                    { "path": "/s/legacy/build", "reason": "git_tracked", "detail": null }
                ],
                "warnings": [
                    { "path": "/s/locked", "message": "Permission denied (os error 13)" }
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

    #[test]
    fn dry_run_report_and_git_failure() {
        let now = SystemTime::now();
        let artifacts = [artifact("/s/p/target", "rust", 1, Some(now + DAY))];
        let skipped = [Skipped {
            artifact: artifact("/s/q/target", "rust", 0, None),
            reason: SkipReason::GitCheckFailed("fatal: not a git repository".into()),
        }];
        let report = Report::new(&ReportInput {
            dry_run: true,
            roots: &[PathBuf::from("/s")],
            git_missing: true,
            artifacts: &artifacts,
            outcomes: &[Outcome::WouldDelete],
            skipped: &skipped,
            warnings: &[],
            now,
        });
        let value = serde_json::to_value(&report).unwrap();
        assert_eq!(value["dry_run"], true);
        assert_eq!(value["git_available"], false);
        assert_eq!(value["artifacts"][0]["status"], "would_delete");
        assert_eq!(value["artifacts"][0]["age_days"], 0);
        assert_eq!(value["skipped"][0]["reason"], "git_check_failed");
        assert_eq!(value["skipped"][0]["detail"], "fatal: not a git repository");
        assert_eq!(value["summary"]["deleted"], 0);
    }
}
