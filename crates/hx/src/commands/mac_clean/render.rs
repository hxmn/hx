use hx_core::human::format_size;
use hx_mac_clean::Item;

use crate::ui::listing::{Table, column_width};
use crate::ui::text::{RenderContext, plural};

pub fn table(items: &[Item], cx: &RenderContext) -> Table {
    let cells: Vec<[String; 4]> = items
        .iter()
        .map(|item| {
            [
                format_size(item.size_bytes),
                item.kind.name().to_string(),
                cx.age(item.last_modified),
                cx.path(&item.path),
            ]
        })
        .collect();
    let kw = column_width("KIND", cells.iter().map(|[_, kind, ..]| kind));
    let mw = column_width("MODIFIED", cells.iter().map(|[_, _, modified, _]| modified));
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

pub fn item_count(count: usize) -> String {
    plural(count, "item", "items")
}

pub fn found_line(count: usize, bytes: u64) -> String {
    format!("Found {} ({}).", item_count(count), format_size(bytes))
}

pub fn deleted_line(deleted: usize, bytes: u64, failed: usize) -> String {
    let deleted = item_count(deleted);
    let size = format_size(bytes);
    if failed == 0 {
        format!("Deleted {deleted} ({size}).")
    } else {
        format!("Deleted {deleted} ({size}); {failed} failed.")
    }
}

#[cfg(test)]
mod tests;
