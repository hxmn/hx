use hx_clone::{Outcome, Repository};

use super::report::{Summary, status_name};
use crate::ui::text::{RenderContext, plural};

/// The header and one line per repository, without those that were skipped.
/// Empty when there is nothing to list.
pub fn table(repositories: &[Repository], cx: &RenderContext) -> Vec<String> {
    let rows: Vec<String> = repositories
        .iter()
        .filter(|repo| repo.outcome != Outcome::Skipped)
        .map(|repo| {
            format!(
                "{:<6}  {}",
                status_name(&repo.outcome),
                shown_path(repo, cx)
            )
        })
        .collect();
    if rows.is_empty() {
        return rows;
    }
    std::iter::once("STATUS  REPOSITORY".to_string())
        .chain(rows)
        .collect()
}

fn shown_path(repository: &Repository, cx: &RenderContext) -> String {
    // A refused name can hold control characters: docs/adrs/ADR-0017-clone-listing-and-safety.md
    cx.path(&repository.path).escape_debug().to_string()
}

/// `3 repositories, 1 private: 1 cloned, 2 skipped (already there).`
pub fn summary_line(summary: &Summary) -> String {
    if summary.found == 0 {
        return "No repositories found.".to_string();
    }
    let counts: Vec<String> = [
        (summary.cloned, "cloned"),
        (summary.skipped, "skipped (already there)"),
        (summary.failed, "failed"),
    ]
    .iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, name)| format!("{count} {name}"))
    .collect();
    let private = match summary.private {
        0 => String::new(),
        count => format!(", {count} private"),
    };
    format!(
        "{}{private}: {}.",
        plural(summary.found, "repository", "repositories"),
        counts.join(", ")
    )
}

/// What git said about each repository that failed.
pub fn error_lines(repositories: &[Repository], cx: &RenderContext) -> Vec<String> {
    repositories
        .iter()
        .filter_map(|repo| match &repo.outcome {
            Outcome::Failed { message } => Some(format!(
                "error: cannot clone {}:\n  {}",
                shown_path(repo, cx),
                message.replace('\n', "\n  ")
            )),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::time::SystemTime;

    fn repo(name: &str, outcome: Outcome) -> Repository {
        Repository {
            name: name.to_string(),
            path: PathBuf::from("/s").join(name),
            url: String::new(),
            is_private: name == "a",
            outcome,
        }
    }

    #[test]
    fn a_run_is_shown_as_a_table_and_a_summary() {
        let cx = RenderContext {
            now: SystemTime::now(),
            current_dir: Some(Path::new("/s")),
            home: None,
        };
        let message = "fatal: one\ntwo".to_string();
        let repos = [
            repo("a", Outcome::Cloned),
            repo("b", Outcome::Skipped),
            repo("c\u{1b}", Outcome::Failed { message }),
        ];
        assert_eq!(
            table(&repos, &cx),
            ["STATUS  REPOSITORY", "cloned  a", "failed  c\\u{1b}"]
        );
        assert_eq!(
            summary_line(&Summary::new(&repos)),
            "3 repositories, 1 private: 1 cloned, 1 skipped (already there), 1 failed."
        );
        assert_eq!(
            error_lines(&repos, &cx),
            ["error: cannot clone c\\u{1b}:\n  fatal: one\n  two"]
        );
    }

    #[test]
    fn a_run_without_changes_has_no_table() {
        let cx = RenderContext {
            now: SystemTime::now(),
            current_dir: None,
            home: None,
        };
        assert_eq!(
            table(&[repo("a", Outcome::Skipped)], &cx),
            Vec::<String>::new()
        );
        assert_eq!(summary_line(&Summary::new(&[])), "No repositories found.");
    }
}
