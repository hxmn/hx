use std::path::Path;

use hx_dedup::{Dirs, Found, Match, Mode, Warning};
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
    pub dirs: &'a Dirs,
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
            duplicates: path_text(input.dirs.duplicates()),
            originals: input
                .dirs
                .originals()
                .iter()
                .map(|dir| path_text(dir))
                .collect(),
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
mod tests;
