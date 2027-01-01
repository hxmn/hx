use std::path::Path;

use hx_transfer::{Action, DateSource, Item, Kind, Outcome, Plan, Warning};
use serde::Serialize;

use crate::ui::text::error_chain;

/// Every value of `action`, `status`, `kind` and `date_source`.
#[cfg(test)]
pub const DOCUMENTED_NAMES: &[&str] = &[
    "copy",
    "move",
    "would_copy",
    "would_move",
    "copied",
    "moved",
    "skipped",
    "failed",
    "file",
    "symlink",
    "directory",
    "metadata",
    "file_name",
    "modified",
];

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema_version: u32,
    pub action: &'static str,
    pub dry_run: bool,
    pub items: Vec<ItemEntry>,
    pub warnings: Vec<WarningEntry>,
    pub summary: Summary,
}

#[derive(Debug, Serialize)]
pub struct ItemEntry {
    pub source: String,
    pub target: String,
    pub kind: &'static str,
    pub size_bytes: u64,
    pub date: Option<String>,
    pub date_source: Option<&'static str>,
    pub status: &'static str,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct WarningEntry {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub found: usize,
    /// Files and symlinks that were transferred, or would be in a dry run.
    pub files: usize,
    pub file_bytes: u64,
    /// Directories that were moved as a whole, or would be in a dry run.
    pub directories: usize,
    pub skipped: usize,
    pub failed: usize,
    pub dated_by_modification: usize,
    pub hidden_left_out: usize,
    pub symlinks_left_out: usize,
}

impl Summary {
    /// Counts what happened. `outcomes` is empty in a dry run.
    pub fn new(plan: &Plan, outcomes: &[Outcome]) -> Self {
        let mut summary = Self {
            found: plan.items.len(),
            hidden_left_out: plan.hidden,
            symlinks_left_out: plan.symlinks,
            ..Self::default()
        };
        for (index, item) in plan.items.iter().enumerate() {
            if item.date.map(|date| date.source) == Some(DateSource::Modified) {
                summary.dated_by_modification += 1;
            }
            match outcomes.get(index) {
                Some(Outcome::Failed(_)) => summary.failed += 1,
                _ if item.is_present => summary.skipped += 1,
                _ if item.kind == Kind::Directory => summary.directories += 1,
                _ => {
                    summary.files += 1;
                    summary.file_bytes += item.size_bytes;
                }
            }
        }
        summary
    }
}

impl Report {
    pub fn new(
        action: Action,
        dry_run: bool,
        plan: &Plan,
        outcomes: &[Outcome],
        warnings: &[Warning],
        summary: Summary,
    ) -> Self {
        let items = plan.items.iter().enumerate();
        Self {
            schema_version: 1,
            action: match action {
                Action::Copy => "copy",
                Action::Move => "move",
            },
            dry_run,
            items: items
                .map(|(index, item)| item_entry(action, item, outcomes.get(index)))
                .collect(),
            warnings: warnings
                .iter()
                .map(|warning| WarningEntry {
                    path: path_text(&warning.path),
                    message: warning.message.clone(),
                })
                .collect(),
            summary,
        }
    }
}

fn item_entry(action: Action, item: &Item, outcome: Option<&Outcome>) -> ItemEntry {
    let status = match (outcome, action) {
        (Some(Outcome::Failed(_)), _) => "failed",
        _ if item.is_present => "skipped",
        (None, Action::Copy) => "would_copy",
        (None, Action::Move) => "would_move",
        (Some(_), Action::Copy) => "copied",
        (Some(_), Action::Move) => "moved",
    };
    ItemEntry {
        source: path_text(&item.source),
        target: match outcome {
            Some(Outcome::Done(path)) => path_text(path),
            _ => path_text(&item.target.path()),
        },
        kind: item.kind.name(),
        size_bytes: item.size_bytes,
        date: item
            .date
            .map(|date| date.time.format("%Y-%m-%dT%H:%M:%S").to_string()),
        date_source: item.date.map(|date| date.source.name()),
        status,
        error: match outcome {
            Some(Outcome::Failed(err)) => Some(error_chain(err)),
            _ => None,
        },
    }
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
