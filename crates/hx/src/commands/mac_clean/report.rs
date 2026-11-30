//! What happened to the listed items, and the `--json` report of
//! `hx mac-clean` (plan US-02, section 4.7, schema version 1).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use hx_mac_clean::{Item, Kind, ScanWarning};
use serde::Serialize;

/// What happened to one listed item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    WouldDelete,
    Deleted,
    Failed(String),
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub found: usize,
    pub found_bytes: u64,
    pub deleted: usize,
    pub deleted_bytes: u64,
    pub failed: usize,
    pub fresh_leftovers: usize,
}

impl Summary {
    /// `outcomes[i]` belongs to `items[i]`.
    pub fn new(items: &[Item], outcomes: &[Outcome], fresh_leftovers: usize) -> Self {
        let mut summary = Summary {
            fresh_leftovers,
            ..Default::default()
        };
        for (item, outcome) in items.iter().zip(outcomes) {
            summary.found += 1;
            summary.found_bytes += item.size_bytes;
            match outcome {
                Outcome::WouldDelete => {}
                Outcome::Deleted => {
                    summary.deleted += 1;
                    summary.deleted_bytes += item.size_bytes;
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
    pub home: String,
    pub app_dirs: Vec<String>,
    pub apps_found: usize,
    pub kinds: Vec<&'static str>,
    pub leftovers_searched: bool,
    pub items: Vec<ItemEntry>,
    pub warnings: Vec<WarningEntry>,
    pub summary: Summary,
}

#[derive(Debug, Serialize)]
pub struct ItemEntry {
    pub path: String,
    pub kind: &'static str,
    pub bundle_id: Option<String>,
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
pub struct WarningEntry {
    pub path: String,
    pub message: String,
}

/// Everything the report is built from.
pub struct ReportInput<'a> {
    pub dry_run: bool,
    pub home: &'a Path,
    pub app_dirs: &'a [PathBuf],
    pub apps_found: usize,
    pub kinds: &'a [Kind],
    pub leftovers_searched: bool,
    /// Sorted as listed; `outcomes[i]` belongs to `items[i]`.
    pub items: &'a [Item],
    pub outcomes: &'a [Outcome],
    pub warnings: &'a [ScanWarning],
    pub fresh_leftovers: usize,
    pub now: SystemTime,
}

impl Report {
    pub fn new(input: &ReportInput) -> Self {
        let items = input
            .items
            .iter()
            .zip(input.outcomes)
            .map(|(item, outcome)| {
                let (status, error) = match outcome {
                    Outcome::WouldDelete => (Status::WouldDelete, None),
                    Outcome::Deleted => (Status::Deleted, None),
                    Outcome::Failed(message) => (Status::Failed, Some(message.clone())),
                };
                ItemEntry {
                    path: text(&item.path),
                    kind: item.kind.name(),
                    bundle_id: item.bundle_id.clone(),
                    size_bytes: item.size_bytes,
                    last_modified_unix: item.last_modified.and_then(unix_seconds),
                    age_days: item.last_modified.map(|time| age_days(time, input.now)),
                    status,
                    error,
                }
            })
            .collect();
        Self {
            schema_version: 1,
            dry_run: input.dry_run,
            home: text(input.home),
            app_dirs: input.app_dirs.iter().map(|dir| text(dir)).collect(),
            apps_found: input.apps_found,
            kinds: input.kinds.iter().map(|kind| kind.name()).collect(),
            leftovers_searched: input.leftovers_searched,
            items,
            warnings: input
                .warnings
                .iter()
                .map(|warning| WarningEntry {
                    path: text(&warning.path),
                    message: warning.message.clone(),
                })
                .collect(),
            summary: Summary::new(input.items, input.outcomes, input.fresh_leftovers),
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

    fn item(path: &str, kind: Kind, id: Option<&str>, size: u64, age: Option<Duration>) -> Item {
        Item {
            path: PathBuf::from(path),
            kind,
            bundle_id: id.map(str::to_string),
            last_modified: age.map(|age| now() - age),
            size_bytes: size,
        }
    }

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    }

    #[test]
    fn summary_counts_outcomes() {
        let items = [
            item("/h/a", Kind::Cache, None, 300, None),
            item("/h/b", Kind::Cache, None, 200, None),
            item("/h/c", Kind::Cache, None, 100, None),
        ];
        let outcomes = [
            Outcome::Deleted,
            Outcome::Failed("Permission denied".into()),
            Outcome::WouldDelete,
        ];
        assert_eq!(
            Summary::new(&items, &outcomes, 2),
            Summary {
                found: 3,
                found_bytes: 600,
                deleted: 1,
                deleted_bytes: 300,
                failed: 1,
                fresh_leftovers: 2,
            }
        );
        assert_eq!(Summary::new(&[], &[], 0), Summary::default());
    }

    #[test]
    fn report_serializes_expected_shape() {
        let items = [
            item(
                "/Users/u/Library/Caches/Homebrew",
                Kind::Cache,
                None,
                300,
                Some(371 * DAY),
            ),
            item(
                "/Users/u/Library/Preferences/com.gone.Editor.plist",
                Kind::Leftover,
                Some("com.gone.Editor"),
                200,
                None,
            ),
        ];
        let outcomes = [
            Outcome::Deleted,
            Outcome::Failed("Operation not permitted (os error 1)".into()),
        ];
        let warnings = [ScanWarning {
            path: PathBuf::from("/Users/u/Library/Containers/com.gone.Editor"),
            message: "unreadable entries: 2".into(),
        }];
        let report = Report::new(&ReportInput {
            dry_run: false,
            home: Path::new("/Users/u"),
            app_dirs: &[
                PathBuf::from("/Applications"),
                PathBuf::from("/Users/u/Applications"),
            ],
            apps_found: 87,
            kinds: &Kind::ALL,
            leftovers_searched: true,
            items: &items,
            outcomes: &outcomes,
            warnings: &warnings,
            fresh_leftovers: 3,
            now: now(),
        });
        let value: Value = serde_json::to_value(&report).unwrap();
        assert_eq!(
            value,
            json!({
                "schema_version": 1,
                "dry_run": false,
                "home": "/Users/u",
                "app_dirs": ["/Applications", "/Users/u/Applications"],
                "apps_found": 87,
                "kinds": ["leftover", "cache", "log", "xcode", "installer"],
                "leftovers_searched": true,
                "items": [
                    {
                        "path": "/Users/u/Library/Caches/Homebrew",
                        "kind": "cache",
                        "bundle_id": null,
                        "size_bytes": 300,
                        "last_modified_unix": 1_800_000_000 - 371 * 86_400,
                        "age_days": 371,
                        "status": "deleted",
                        "error": null
                    },
                    {
                        "path": "/Users/u/Library/Preferences/com.gone.Editor.plist",
                        "kind": "leftover",
                        "bundle_id": "com.gone.Editor",
                        "size_bytes": 200,
                        "last_modified_unix": null,
                        "age_days": null,
                        "status": "failed",
                        "error": "Operation not permitted (os error 1)"
                    }
                ],
                "warnings": [
                    {
                        "path": "/Users/u/Library/Containers/com.gone.Editor",
                        "message": "unreadable entries: 2"
                    }
                ],
                "summary": {
                    "found": 2,
                    "found_bytes": 500,
                    "deleted": 1,
                    "deleted_bytes": 300,
                    "failed": 1,
                    "fresh_leftovers": 3
                }
            })
        );
    }

    #[test]
    fn dry_run_report() {
        let items = [item("/h/Library/Logs/x", Kind::Log, None, 1, Some(DAY))];
        let report = Report::new(&ReportInput {
            dry_run: true,
            home: Path::new("/h"),
            app_dirs: &[],
            apps_found: 0,
            kinds: &[Kind::Log],
            leftovers_searched: false,
            items: &items,
            outcomes: &[Outcome::WouldDelete],
            warnings: &[],
            fresh_leftovers: 0,
            now: now() - 2 * DAY,
        });
        let value = serde_json::to_value(&report).unwrap();
        assert_eq!(value["dry_run"], true);
        assert_eq!(value["kinds"], json!(["log"]));
        assert_eq!(value["leftovers_searched"], false);
        assert_eq!(value["items"][0]["status"], "would_delete");
        // Modified after `now`: counts as age zero.
        assert_eq!(value["items"][0]["age_days"], 0);
        assert_eq!(value["summary"]["deleted"], 0);
    }
}
