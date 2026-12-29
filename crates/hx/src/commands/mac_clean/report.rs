use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use hx_mac_clean::{Item, ItemKind, Warning};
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
    pub kinds: &'a [ItemKind],
    pub leftovers_searched: bool,
    /// Sorted as listed; `outcomes[i]` belongs to `items[i]`.
    pub items: &'a [Item],
    pub outcomes: &'a [Outcome],
    pub warnings: &'a [Warning],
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
                    path: path_text(&item.path),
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
            home: path_text(input.home),
            app_dirs: input.app_dirs.iter().map(|dir| path_text(dir)).collect(),
            apps_found: input.apps_found,
            kinds: input.kinds.iter().map(|kind| kind.name()).collect(),
            leftovers_searched: input.leftovers_searched,
            items,
            warnings: input
                .warnings
                .iter()
                .map(|warning| WarningEntry {
                    path: path_text(&warning.path),
                    message: warning.message.clone(),
                })
                .collect(),
            summary: Summary::new(input.items, input.outcomes, input.fresh_leftovers),
        }
    }
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn unix_seconds(time: SystemTime) -> Option<u64> {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

fn age_days(time: SystemTime, now: SystemTime) -> u64 {
    now.duration_since(time).unwrap_or(Duration::ZERO).as_secs() / 86_400
}

#[cfg(test)]
mod tests;
