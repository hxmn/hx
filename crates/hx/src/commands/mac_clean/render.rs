//! Text shown by `hx mac-clean`: the table and the summary lines.

use hx_core::human::format_size;
use hx_mac_clean::Item;

use crate::ui::text::{RenderContext, plural};

pub struct Table {
    pub header: String,
    /// One row per item, in the same order.
    pub rows: Vec<String>,
}

pub fn table(items: &[Item], ctx: &RenderContext) -> Table {
    let cells: Vec<[String; 4]> = items
        .iter()
        .map(|item| {
            [
                format_size(item.size_bytes),
                item.kind.name().to_string(),
                ctx.age(item.last_modified),
                ctx.path(&item.path),
            ]
        })
        .collect();
    let width = |column: usize, header: &str| {
        cells
            .iter()
            .map(|row| row[column].chars().count())
            .chain([header.len()])
            .max()
            .unwrap_or(0)
    };
    let kw = width(1, "KIND");
    let mw = width(2, "MODIFIED");
    let line = |size: &str, kind: &str, modified: &str, path: &str| {
        format!("{size:>10}  {kind:<kw$}  {modified:<mw$}  {path}")
    };
    Table {
        header: line("SIZE", "KIND", "MODIFIED", "PATH"),
        rows: cells
            .iter()
            .map(|[size, kind, modified, path]| line(size, kind, modified, path))
            .collect(),
    }
}

pub fn items(count: usize) -> String {
    plural(count, "item", "items")
}

pub fn found_line(count: usize, bytes: u64) -> String {
    format!("Found {} ({}).", items(count), format_size(bytes))
}

pub fn deleted_line(deleted: usize, bytes: u64, failed: usize) -> String {
    let deleted = items(deleted);
    let size = format_size(bytes);
    if failed == 0 {
        format!("Deleted {deleted} ({size}).")
    } else {
        format!("Deleted {deleted} ({size}); {failed} failed.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hx_mac_clean::Kind;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    const DAY: Duration = Duration::from_secs(86_400);

    fn item(path: &str, kind: Kind, size: u64, modified: Option<SystemTime>) -> Item {
        Item {
            path: PathBuf::from(path),
            kind,
            bundle_id: None,
            last_modified: modified,
            size_bytes: size,
        }
    }

    #[test]
    fn table_aligns_columns() {
        let now = SystemTime::now();
        let ctx = RenderContext {
            now,
            cwd: None,
            home: Some(Path::new("/Users/u")),
        };
        let items = [
            item(
                "/Users/u/Library/Developer/Xcode/DerivedData/App-abc",
                Kind::Xcode,
                3 * 1024 * 1024,
                Some(now - 400 * DAY),
            ),
            item(
                "/Users/u/Library/Preferences/com.gone.editor.plist",
                Kind::Leftover,
                4096,
                Some(now - 40 * DAY),
            ),
            item("/Volumes/x/Downloads/a.dmg", Kind::Installer, 512, None),
        ];
        let table = table(&items, &ctx);
        assert_eq!(table.header, "      SIZE  KIND       MODIFIED     PATH");
        assert_eq!(
            table.rows,
            [
                "   3.0 MiB  xcode      1 year ago   ~/Library/Developer/Xcode/DerivedData/App-abc",
                "   4.0 KiB  leftover   1 month ago  ~/Library/Preferences/com.gone.editor.plist",
                "     512 B  installer  unknown      /Volumes/x/Downloads/a.dmg",
            ]
        );
    }

    #[test]
    fn empty_table_has_only_a_header() {
        let ctx = RenderContext {
            now: SystemTime::now(),
            cwd: None,
            home: None,
        };
        let table = table(&[], &ctx);
        assert_eq!(table.header, "      SIZE  KIND  MODIFIED  PATH");
        assert!(table.rows.is_empty());
    }

    #[test]
    fn summary_lines() {
        assert_eq!(found_line(1, 1024), "Found 1 item (1.0 KiB).");
        assert_eq!(found_line(3, 3072), "Found 3 items (3.0 KiB).");
        assert_eq!(deleted_line(1, 512, 0), "Deleted 1 item (512 B).");
        assert_eq!(deleted_line(0, 0, 0), "Deleted 0 items (0 B).");
        assert_eq!(
            deleted_line(2, 2048, 1),
            "Deleted 2 items (2.0 KiB); 1 failed."
        );
    }
}
