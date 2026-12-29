use std::collections::HashSet;
use std::path::Path;

use hx_clean::Artifact;
use hx_core::human::format_size;

use crate::ui::listing::{Table, column_width};
use crate::ui::text::{RenderContext, plural};

pub fn table(artifacts: &[Artifact], cx: &RenderContext) -> Table {
    let cells: Vec<[String; 4]> = artifacts
        .iter()
        .map(|a| {
            [
                format_size(a.size_bytes),
                a.dir_name.clone(),
                cx.age(a.last_modified),
                cx.path(&a.project),
            ]
        })
        .collect();
    let aw = column_width("ARTIFACT", cells.iter().map(|[_, dir, ..]| dir));
    let mw = column_width("MODIFIED", cells.iter().map(|[_, _, modified, _]| modified));
    let line = |size: &str, dir: &str, modified: &str, project: &str| {
        format!("{size:>10}  {dir:<aw$}  {modified:<mw$}  {project}")
    };
    Table {
        header: line("SIZE", "ARTIFACT", "MODIFIED", "PROJECT"),
        rows: cells
            .iter()
            .map(|[size, dir, modified, project]| line(size, dir, modified, project))
            .collect(),
    }
}

pub fn total_size(artifacts: &[Artifact]) -> u64 {
    artifacts.iter().map(|a| a.size_bytes).sum()
}

pub fn found_line(artifacts: &[Artifact]) -> String {
    let projects: HashSet<&Path> = artifacts.iter().map(|a| a.project.as_path()).collect();
    format!(
        "Found {} in {} ({}).",
        plural(artifacts.len(), "directory", "directories"),
        plural(projects.len(), "project", "projects"),
        format_size(total_size(artifacts)),
    )
}

pub fn deleted_line(deleted: usize, bytes: u64, failed: usize) -> String {
    let deleted = plural(deleted, "directory", "directories");
    let size = format_size(bytes);
    if failed == 0 {
        format!("Deleted {deleted} ({size}).")
    } else {
        format!("Deleted {deleted} ({size}); {failed} failed.")
    }
}

#[cfg(test)]
mod tests;
