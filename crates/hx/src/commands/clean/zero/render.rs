use hx_clean::ScannedFile;
use hx_core::human::format_size;

use crate::commands::clean::report::Summary;
use crate::ui::listing::{Table, column_width};
use crate::ui::text::{RenderContext, plural};

pub fn table(files: &[ScannedFile], cx: &RenderContext) -> Table {
    let cells: Vec<[String; 3]> = files
        .iter()
        .map(|file| {
            [
                format_size(file.size_bytes),
                cx.age(file.last_modified),
                cx.path(&file.path),
            ]
        })
        .collect();
    let mw = column_width("MODIFIED", cells.iter().map(|[_, modified, _]| modified));
    let line =
        |size: &str, modified: &str, file: &str| format!("{size:>10}  {modified:<mw$}  {file}");
    Table {
        header: line("SIZE", "MODIFIED", "FILE"),
        rows: cells
            .iter()
            .map(|[size, modified, file]| line(size, modified, file))
            .collect(),
    }
}

pub fn found_line(files: &[ScannedFile]) -> String {
    let total: u64 = files.iter().map(|file| file.size_bytes).sum();
    format!(
        "Found {} with only zero bytes ({}).",
        plural(files.len(), "file", "files"),
        format_size(total)
    )
}

pub fn deleted_line(summary: &Summary) -> String {
    let deleted = plural(summary.deleted, "file", "files");
    let size = format_size(summary.deleted_bytes);
    match summary.failed {
        0 => format!("Deleted {deleted} ({size})."),
        failed => format!("Deleted {deleted} ({size}); {failed} failed."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    fn file(path: &str, size_bytes: u64, last_modified: Option<SystemTime>) -> ScannedFile {
        ScannedFile {
            path: PathBuf::from(path),
            size_bytes,
            last_modified,
        }
    }

    #[test]
    fn table_aligns_columns() {
        let now = SystemTime::now();
        let cx = RenderContext {
            now,
            current_dir: Some(Path::new("/data")),
            home: None,
        };
        let year = Duration::from_hours(24 * 400);
        let files = [
            file("/data/a/trip.mov", 1536, Some(now - year)),
            file("/other/b.jpg", 512, Some(now)),
        ];
        let table = table(&files, &cx);
        assert_eq!(table.header, "      SIZE  MODIFIED    FILE");
        assert_eq!(
            table.rows,
            [
                "   1.5 KiB  1 year ago  a/trip.mov",
                "     512 B  today       /other/b.jpg",
            ]
        );
    }

    #[test]
    fn summary_lines_count_files_and_bytes() {
        let files = [file("/a", 1024, None), file("/b", 1024, None)];
        assert_eq!(
            found_line(&files[..1]),
            "Found 1 file with only zero bytes (1.0 KiB)."
        );
        assert_eq!(
            found_line(&files),
            "Found 2 files with only zero bytes (2.0 KiB)."
        );
        let mut summary = Summary {
            deleted: 1,
            deleted_bytes: 512,
            ..Summary::default()
        };
        assert_eq!(deleted_line(&summary), "Deleted 1 file (512 B).");
        summary.failed = 2;
        assert_eq!(deleted_line(&summary), "Deleted 1 file (512 B); 2 failed.");
    }
}
