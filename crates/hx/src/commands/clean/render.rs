//! Text shown by `hx clean`: the table and the summary lines (plan 4.3).

use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, SystemTime};

use hx_clean::Artifact;
use hx_core::human::{display_path, format_age, format_size};

/// What row text depends on besides the artifact itself.
pub struct RenderContext<'a> {
    pub now: SystemTime,
    pub cwd: Option<&'a Path>,
    pub home: Option<&'a Path>,
}

impl RenderContext<'_> {
    pub fn path(&self, path: &Path) -> String {
        display_path(path, self.cwd, self.home)
    }
}

pub struct Table {
    pub header: String,
    /// One row per artifact, in the same order.
    pub rows: Vec<String>,
}

pub fn table(artifacts: &[Artifact], ctx: &RenderContext) -> Table {
    let cells: Vec<[String; 4]> = artifacts
        .iter()
        .map(|a| {
            [
                format_size(a.size_bytes),
                a.dir_name.clone(),
                modified(a.last_modified, ctx.now),
                ctx.path(&a.project),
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
    let aw = width(1, "ARTIFACT");
    let mw = width(2, "MODIFIED");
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

fn modified(last_modified: Option<SystemTime>, now: SystemTime) -> String {
    match last_modified {
        None => "unknown".to_string(),
        Some(time) => format_age(now.duration_since(time).unwrap_or(Duration::ZERO)),
    }
}

/// `plural(1, "directory", "directories")` is `1 directory`.
pub fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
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
mod tests {
    use super::*;
    use std::path::PathBuf;

    const DAY: Duration = Duration::from_secs(86_400);

    fn artifact(project: &Path, dir: &str, size: u64, modified: Option<SystemTime>) -> Artifact {
        Artifact {
            path: project.join(dir),
            dir_name: dir.into(),
            rule: "test".into(),
            project: project.to_path_buf(),
            last_modified: modified,
            size_bytes: size,
        }
    }

    #[test]
    fn table_aligns_columns() {
        let now = SystemTime::now();
        let cwd = PathBuf::from("/work");
        let ctx = RenderContext {
            now,
            cwd: Some(&cwd),
            home: None,
        };
        let artifacts = [
            artifact(
                &cwd.join("web"),
                "node_modules",
                1536,
                Some(now - 400 * DAY),
            ),
            artifact(&cwd.join("api"), "target", 512, Some(now)),
        ];
        let table = table(&artifacts, &ctx);
        assert_eq!(
            table.header,
            "      SIZE  ARTIFACT      MODIFIED    PROJECT"
        );
        assert_eq!(
            table.rows,
            [
                "   1.5 KiB  node_modules  1 year ago  web",
                "     512 B  target        today       api",
            ]
        );
    }

    #[test]
    fn unknown_time_is_shown_as_unknown() {
        let now = SystemTime::now();
        let ctx = RenderContext {
            now,
            cwd: None,
            home: None,
        };
        let artifacts = [
            artifact(Path::new("/p"), ".venv", 0, None),
            artifact(Path::new("/q"), "target", 0, Some(now + DAY)),
        ];
        let table = table(&artifacts, &ctx);
        assert!(
            table.rows[0].ends_with("  unknown   /p"),
            "{:?}",
            table.rows
        );
        // A time in the future counts as age zero.
        assert!(
            table.rows[1].ends_with("  today     /q"),
            "{:?}",
            table.rows
        );
    }

    #[test]
    fn summary_lines() {
        let one = [artifact(Path::new("/p"), "target", 1024, None)];
        assert_eq!(
            found_line(&one),
            "Found 1 directory in 1 project (1.0 KiB)."
        );
        let three = [
            artifact(Path::new("/p"), "target", 1024, None),
            artifact(Path::new("/p"), "node_modules", 1024, None),
            artifact(Path::new("/q"), "target", 1024, None),
        ];
        assert_eq!(
            found_line(&three),
            "Found 3 directories in 2 projects (3.0 KiB)."
        );
        assert_eq!(deleted_line(1, 512, 0), "Deleted 1 directory (512 B).");
        assert_eq!(deleted_line(0, 0, 0), "Deleted 0 directories (0 B).");
        assert_eq!(
            deleted_line(2, 2048, 1),
            "Deleted 2 directories (2.0 KiB); 1 failed."
        );
    }
}
