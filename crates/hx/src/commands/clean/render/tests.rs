use super::*;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

const DAY: Duration = Duration::from_hours(24);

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
    let cx = RenderContext {
        now,
        current_dir: Some(&cwd),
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
    let table = table(&artifacts, &cx);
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
    let cx = RenderContext {
        now,
        current_dir: None,
        home: None,
    };
    let artifacts = [
        artifact(Path::new("/p"), ".venv", 0, None),
        artifact(Path::new("/q"), "target", 0, Some(now + DAY)),
    ];
    let table = table(&artifacts, &cx);
    assert!(
        table.rows[0].ends_with("  unknown   /p"),
        "{:?}",
        table.rows
    );
    assert!(
        table.rows[1].ends_with("  today     /q"),
        "{:?}",
        table.rows
    );
}

#[test]
fn summary_lines_count_directories_and_bytes() {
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
