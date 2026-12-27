use hx_core::human::format_size;
use hx_dedup::{Match, Mode};

use crate::ui::prompt::Wording;
use crate::ui::text::{RenderContext, plural};

/// The words of the questions, by mode.
pub fn wording(mode: Mode) -> Wording {
    let (verb, pick) = match mode {
        Mode::Delete => ("Delete", "Select files to delete"),
        Mode::Symlink => ("Symlink", "Select files to replace with symlinks"),
        Mode::Hardlink => ("Hardlink", "Select files to replace with hardlinks"),
    };
    Wording {
        verb,
        one: "file",
        many: "files",
        pick,
    }
}

pub struct Table {
    pub header: String,
    /// One row per match, in the same order.
    pub rows: Vec<String>,
}

pub fn table(matches: &[Match], cx: &RenderContext) -> Table {
    let cells: Vec<[String; 3]> = matches
        .iter()
        .map(|m| {
            [
                format_size(m.size_bytes),
                cx.path(&m.duplicate),
                cx.path(&m.original),
            ]
        })
        .collect();
    let dw = cells
        .iter()
        .map(|row| row[1].chars().count())
        .chain(["DUPLICATE".len()])
        .max()
        .unwrap_or(0);
    let line = |size: &str, duplicate: &str, original: &str| {
        format!("{size:>10}  {duplicate:<dw$}  {original}")
    };
    Table {
        header: line("SIZE", "DUPLICATE", "ORIGINAL"),
        rows: cells
            .iter()
            .map(|[size, duplicate, original]| line(size, duplicate, original))
            .collect(),
    }
}

pub fn found_line(count: usize, bytes: u64) -> String {
    format!(
        "Found {} ({}).",
        plural(count, "duplicate", "duplicates"),
        format_size(bytes)
    )
}

/// What a run that acted did, in one line.
pub fn done_line(
    mode: Mode,
    done: usize,
    bytes: u64,
    removed_dirs: usize,
    failed: usize,
) -> String {
    let files = plural(done, "file", "files");
    let size = format_size(bytes);
    let mut line = match mode {
        Mode::Delete => format!("Deleted {files} ({size})"),
        Mode::Symlink => format!("Replaced {files} with symlinks ({size})"),
        Mode::Hardlink => format!("Replaced {files} with hardlinks ({size})"),
    };
    if removed_dirs > 0 {
        line.push_str(&format!(
            "; removed {}",
            plural(removed_dirs, "empty directory", "empty directories")
        ));
    }
    if failed > 0 {
        line.push_str(&format!("; {failed} failed"));
    }
    line.push('.');
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::time::SystemTime;

    fn found(duplicate: &str, original: &str, size: u64) -> Match {
        Match {
            duplicate: PathBuf::from(duplicate),
            original: PathBuf::from(original),
            size_bytes: size,
        }
    }

    #[test]
    fn table_aligns_columns() {
        let cx = RenderContext {
            now: SystemTime::now(),
            current_dir: Some(Path::new("/work")),
            home: Some(Path::new("/home/u")),
        };
        let matches = [
            found(
                "/work/import/a.jpg",
                "/home/u/Pictures/2026/a.jpg",
                4 * 1024 * 1024,
            ),
            found("/work/import/longer name.mov", "/data/b.mov", 512),
        ];
        let table = table(&matches, &cx);
        assert_eq!(table.header, "      SIZE  DUPLICATE               ORIGINAL");
        assert_eq!(
            table.rows,
            [
                "   4.0 MiB  import/a.jpg            ~/Pictures/2026/a.jpg",
                "     512 B  import/longer name.mov  /data/b.mov",
            ]
        );
    }

    #[test]
    fn wording_names_the_action() {
        assert_eq!(
            wording(Mode::Delete).all_question(2, 0),
            "Delete all 2 files (0 B)? [y]es / [e]dit selection / [N]o: "
        );
        assert_eq!(
            wording(Mode::Hardlink).selected_question(1, 0),
            "Hardlink 1 file (0 B)? [y/N]: "
        );
        assert_eq!(
            wording(Mode::Symlink).pick,
            "Select files to replace with symlinks"
        );
    }

    #[test]
    fn summary_lines_name_the_action() {
        assert_eq!(found_line(1, 1024), "Found 1 duplicate (1.0 KiB).");
        assert_eq!(found_line(3, 0), "Found 3 duplicates (0 B).");
        assert_eq!(
            done_line(Mode::Delete, 2, 2048, 0, 0),
            "Deleted 2 files (2.0 KiB)."
        );
        assert_eq!(
            done_line(Mode::Delete, 1, 512, 1, 0),
            "Deleted 1 file (512 B); removed 1 empty directory."
        );
        assert_eq!(
            done_line(Mode::Symlink, 3, 0, 0, 1),
            "Replaced 3 files with symlinks (0 B); 1 failed."
        );
        assert_eq!(
            done_line(Mode::Hardlink, 0, 0, 2, 2),
            "Replaced 0 files with hardlinks (0 B); removed 2 empty directories; 2 failed."
        );
    }
}
