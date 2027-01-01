use hx_core::human::format_size;
use hx_transfer::{Action, Item, Outcome, Warning};

use super::report::Summary;
use crate::ui::listing::column_width;
use crate::ui::text::{RenderContext, error_chain, plural};

/// `Copying` or `Moving`.
pub fn doing(action: Action) -> &'static str {
    match action {
        Action::Copy => "Copying",
        Action::Move => "Moving",
    }
}

fn verb(action: Action) -> &'static str {
    match action {
        Action::Copy => "copy",
        Action::Move => "move",
    }
}

/// Where everything would go: a header, one line per item and an empty line.
/// The columns with the date are there only if a format uses it.
pub fn table(action: Action, items: &[Item], cx: &RenderContext) -> Vec<String> {
    if items.is_empty() {
        return Vec::new();
    }
    let sources: Vec<String> = items.iter().map(|item| cx.path(&item.source)).collect();
    let width = column_width("SOURCE", sources.iter());
    let has_dates = items.iter().any(|item| item.date.is_some());
    let line = |status: &str, date: &str, date_source: &str, source: &str, target: &str| {
        let date = if has_dates {
            format!("{date:<19}  {date_source:<9}  ")
        } else {
            String::new()
        };
        format!("{status:<6}  {date}{source:<width$}  {target}")
    };
    let rows = items.iter().zip(&sources).map(|(item, source)| {
        let status = if item.is_present {
            "skip"
        } else {
            verb(action)
        };
        let (date, date_source) = match &item.date {
            Some(date) => (date.time.to_string(), date.source.name()),
            None => (String::new(), ""),
        };
        let target = cx.path(&item.target.path());
        line(status, &date, date_source, source, &target)
    });
    std::iter::once(line("STATUS", "DATE", "DATE FROM", "SOURCE", "TARGET"))
        .chain(rows)
        .chain([String::new()])
        .collect()
}

/// `Copied 3 files (2.0 KiB); 1 skipped (already there); 1 failed.`
pub fn summary_line(action: Action, dry_run: bool, summary: &Summary) -> String {
    if summary.found == 0 {
        return "No files found.".to_string();
    }
    let done = match (dry_run, action) {
        (true, Action::Copy) => "Would copy",
        (true, Action::Move) => "Would move",
        (false, Action::Copy) => "Copied",
        (false, Action::Move) => "Moved",
    };
    let mut what = Vec::new();
    if summary.files > 0 || summary.directories == 0 {
        let files = plural(summary.files, "file", "files");
        what.push(format!("{files} ({})", format_size(summary.file_bytes)));
    }
    if summary.directories > 0 {
        what.push(plural(summary.directories, "directory", "directories"));
    }
    let mut parts = vec![format!("{done} {}", what.join(" and "))];
    if summary.skipped > 0 {
        parts.push(format!("{} skipped (already there)", summary.skipped));
    }
    if summary.failed > 0 {
        parts.push(format!("{} failed", summary.failed));
    }
    format!("{}.", parts.join("; "))
}

/// What the user may want to know about files that were left out or dated by
/// guess.
pub fn notes(summary: &Summary, warnings: &[Warning], cx: &RenderContext) -> Vec<String> {
    let mut lines = Vec::new();
    if summary.dated_by_modification > 0 {
        lines.push(format!(
            "note: {} without a date in the metadata or the name; used the modification time",
            plural(summary.dated_by_modification, "file", "files")
        ));
    }
    if summary.hidden_left_out > 0 {
        lines.push(format!(
            "note: left out {}; --hidden includes them",
            plural(summary.hidden_left_out, "hidden entry", "hidden entries")
        ));
    }
    if summary.symlinks_left_out > 0 {
        lines.push(format!(
            "note: left out {}",
            plural(summary.symlinks_left_out, "symlink", "symlinks")
        ));
    }
    lines.extend(
        warnings
            .iter()
            .map(|warning| format!("warning: {}: {}", cx.path(&warning.path), warning.message)),
    );
    lines
}

/// Why each item failed.
pub fn error_lines(
    action: Action,
    items: &[Item],
    outcomes: &[Outcome],
    cx: &RenderContext,
) -> Vec<String> {
    items
        .iter()
        .zip(outcomes)
        .filter_map(|(item, outcome)| match outcome {
            Outcome::Failed(err) => Some(format!(
                "error: cannot {} {}: {}",
                verb(action),
                cx.path(&item.source),
                error_chain(err)
            )),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hx_transfer::{Kind, Target, TransferError};
    use std::path::{Path, PathBuf};
    use std::time::SystemTime;

    fn item(source: &str, target: &str, is_present: bool) -> Item {
        Item {
            source: PathBuf::from(source),
            target: Target::new(PathBuf::from(target)),
            kind: Kind::File,
            size_bytes: 1024,
            date: None,
            is_present,
        }
    }

    fn context() -> RenderContext<'static> {
        RenderContext {
            now: SystemTime::now(),
            current_dir: Some(Path::new("/work")),
            home: Some(Path::new("/home/u")),
        }
    }

    #[test]
    fn the_table_shows_where_everything_goes() {
        let items = [
            item("/work/a.jpg", "/home/u/Photos/a.jpg", false),
            item("/work/longer name.jpg", "/home/u/Photos/b.jpg", true),
        ];
        assert_eq!(
            table(Action::Move, &items, &context()),
            [
                "STATUS  SOURCE           TARGET",
                "move    a.jpg            ~/Photos/a.jpg",
                "skip    longer name.jpg  ~/Photos/b.jpg",
                "",
            ]
        );
        assert_eq!(table(Action::Copy, &[], &context()), Vec::<String>::new());
    }

    #[test]
    fn the_summary_counts_what_happened() {
        let line = |summary: &Summary| summary_line(Action::Move, false, summary);
        let mut summary = Summary::default();
        assert_eq!(line(&summary), "No files found.");
        summary.found = 1;
        assert_eq!(line(&summary), "Moved 0 files (0 B).");
        summary.directories = 1;
        assert_eq!(line(&summary), "Moved 1 directory.");
        (summary.files, summary.file_bytes) = (2, 2048);
        (summary.skipped, summary.failed) = (3, 1);
        assert_eq!(
            line(&summary),
            "Moved 2 files (2.0 KiB) and 1 directory; 3 skipped (already there); 1 failed."
        );
        assert!(summary_line(Action::Copy, true, &summary).starts_with("Would copy 2 files"));
    }

    #[test]
    fn notes_and_errors_say_what_is_missing() {
        let summary = Summary {
            dated_by_modification: 1,
            hidden_left_out: 2,
            symlinks_left_out: 1,
            ..Summary::default()
        };
        let warning = Warning {
            path: "/work/locked".into(),
            message: "no".into(),
        };
        assert_eq!(
            notes(&summary, &[warning], &context()),
            [
                "note: 1 file without a date in the metadata or the name; used the modification time",
                "note: left out 2 hidden entries; --hidden includes them",
                "note: left out 1 symlink",
                "warning: locked: no",
            ]
        );
        let failed = Outcome::Failed(TransferError::Io(std::io::Error::other("disk full")));
        let items = [item("/work/a", "/b", false)];
        assert_eq!(
            error_lines(Action::Copy, &items, &[failed], &context()),
            ["error: cannot copy a: disk full"]
        );
    }
}
