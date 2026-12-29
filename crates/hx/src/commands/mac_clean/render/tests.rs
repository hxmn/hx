use super::*;
use hx_mac_clean::ItemKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const DAY: Duration = Duration::from_hours(24);

fn item(path: &str, kind: ItemKind, size: u64, modified: Option<SystemTime>) -> Item {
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
    let cx = RenderContext {
        now,
        current_dir: None,
        home: Some(Path::new("/Users/u")),
    };
    let items = [
        item(
            "/Users/u/Library/Developer/Xcode/DerivedData/App-abc",
            ItemKind::Xcode,
            3 * 1024 * 1024,
            Some(now - 400 * DAY),
        ),
        item(
            "/Users/u/Library/Preferences/com.gone.editor.plist",
            ItemKind::Leftover,
            4096,
            Some(now - 40 * DAY),
        ),
        item("/Volumes/x/Downloads/a.dmg", ItemKind::Installer, 512, None),
    ];
    let table = table(&items, &cx);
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
fn an_empty_table_has_only_a_header() {
    let cx = RenderContext {
        now: SystemTime::now(),
        current_dir: None,
        home: None,
    };
    let table = table(&[], &cx);
    assert_eq!(table.header, "      SIZE  KIND  MODIFIED  PATH");
    assert_eq!(table.rows, Vec::<String>::new());
}

#[test]
fn summary_lines_count_items_and_bytes() {
    assert_eq!(found_line(1, 1024), "Found 1 item (1.0 KiB).");
    assert_eq!(found_line(3, 3072), "Found 3 items (3.0 KiB).");
    assert_eq!(deleted_line(1, 512, 0), "Deleted 1 item (512 B).");
    assert_eq!(deleted_line(0, 0, 0), "Deleted 0 items (0 B).");
    assert_eq!(
        deleted_line(2, 2048, 1),
        "Deleted 2 items (2.0 KiB); 1 failed."
    );
}
