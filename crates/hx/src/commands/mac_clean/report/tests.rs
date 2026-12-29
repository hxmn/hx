use super::*;
use serde_json::{Value, json};

const DAY: Duration = Duration::from_hours(24);

fn item(path: &str, kind: ItemKind, id: Option<&str>, size: u64, age: Option<Duration>) -> Item {
    Item {
        path: PathBuf::from(path),
        kind,
        bundle_id: id.map(str::to_string),
        last_modified: age.map(|age| now() - age),
        size_bytes: size,
    }
}

fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_hours(500_000)
}

#[test]
fn summary_counts_outcomes() {
    let items = [
        item("/h/a", ItemKind::Cache, None, 300, None),
        item("/h/b", ItemKind::Cache, None, 200, None),
        item("/h/c", ItemKind::Cache, None, 100, None),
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
fn the_report_has_the_documented_keys() {
    let items = [
        item(
            "/Users/u/Library/Caches/Homebrew",
            ItemKind::Cache,
            None,
            300,
            Some(371 * DAY),
        ),
        item(
            "/Users/u/Library/Preferences/com.gone.Editor.plist",
            ItemKind::Leftover,
            Some("com.gone.Editor"),
            200,
            None,
        ),
    ];
    let outcomes = [
        Outcome::Deleted,
        Outcome::Failed("Operation not permitted (os error 1)".into()),
    ];
    let warnings = [Warning {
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
        kinds: &ItemKind::ALL,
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
fn a_dry_run_reports_what_would_be_deleted() {
    let items = [item("/h/Library/Logs/x", ItemKind::Log, None, 1, Some(DAY))];
    let report = Report::new(&ReportInput {
        dry_run: true,
        home: Path::new("/h"),
        app_dirs: &[],
        apps_found: 0,
        kinds: &[ItemKind::Log],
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
    assert_eq!(value["items"][0]["age_days"], 0);
    assert_eq!(value["summary"]["deleted"], 0);
}
