use hx_pull::{Outcome, PullStep, Repository, SkipReason};

use super::report::{Summary, status_name};
use crate::ui::listing::column_width;
use crate::ui::text::{RenderContext, plural};

/// The header and one line per repository, without those that were already
/// up to date. Empty when there is nothing to list.
pub fn table(repositories: &[Repository], cx: &RenderContext) -> Vec<String> {
    let mut rows = vec![["STATUS", "BRANCH", "DETAILS", "REPOSITORY"].map(String::from)];
    for repo in repositories {
        let Some(details) = details(&repo.outcome) else {
            continue;
        };
        rows.push([
            status_name(&repo.outcome).to_string(),
            repo.branch.clone().unwrap_or_else(|| "-".to_string()),
            details,
            cx.path(&repo.path),
        ]);
    }
    if rows.len() == 1 {
        return Vec::new();
    }
    let sw = column_width("", rows.iter().map(|[status, ..]| status));
    let bw = column_width("", rows.iter().map(|[_, branch, ..]| branch));
    let dw = column_width("", rows.iter().map(|[_, _, details, _]| details));
    rows.iter()
        .map(|[status, branch, details, path]| {
            format!("{status:<sw$}  {branch:<bw$}  {details:<dw$}  {path}")
        })
        .collect()
}

fn details(outcome: &Outcome) -> Option<String> {
    let commits = |count: u64| {
        let word = if count == 1 { "commit" } else { "commits" };
        format!("{count} {word}")
    };
    Some(match outcome {
        Outcome::UpToDate { .. } => return None,
        Outcome::Updated { commits: count } | Outcome::Behind { commits: count } => commits(*count),
        Outcome::Diverged { ahead, behind } => format!("{ahead} ahead, {behind} behind"),
        Outcome::Skipped(reason) => match reason {
            SkipReason::Submodule => "submodule",
            SkipReason::Bare => "no working tree",
            SkipReason::NoRemote => "no remote",
            SkipReason::DetachedHead => "detached HEAD",
            SkipReason::NoCommits => "no commits yet",
            SkipReason::NoUpstream => "no upstream branch",
            SkipReason::UpstreamGone => "upstream branch is gone",
        }
        .to_string(),
        Outcome::Failed { step, .. } => format!("cannot {}", step_verb(*step)),
    })
}

fn step_verb(step: PullStep) -> &'static str {
    match step {
        PullStep::Read => "read",
        PullStep::Fetch => "fetch",
        PullStep::FastForward => "fast-forward",
    }
}

/// `3 repositories: 1 updated, 2 up to date.`
pub fn summary_line(summary: &Summary) -> String {
    if summary.found == 0 {
        return "No git repositories found.".to_string();
    }
    let counts: Vec<String> = [
        (summary.updated, "updated"),
        (summary.behind, "behind"),
        (summary.up_to_date, "up to date"),
        (summary.diverged, "diverged"),
        (summary.skipped, "skipped"),
        (summary.failed, "failed"),
    ]
    .iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, name)| format!("{count} {name}"))
    .collect();
    format!(
        "{}: {}.",
        plural(summary.found, "repository", "repositories"),
        counts.join(", ")
    )
}

/// What git said about each repository that failed.
pub fn error_lines(repositories: &[Repository], cx: &RenderContext) -> Vec<String> {
    repositories
        .iter()
        .filter_map(|repo| match &repo.outcome {
            Outcome::Failed { step, message } => Some(format!(
                "error: cannot {} {}:\n  {}",
                step_verb(*step),
                cx.path(&repo.path),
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

    fn repo(path: &str, branch: Option<&str>, outcome: Outcome) -> Repository {
        Repository {
            path: PathBuf::from(path),
            branch: branch.map(String::from),
            upstream: None,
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
        let failed = Outcome::Failed {
            step: PullStep::Fetch,
            message: "fatal: one\ntwo".into(),
        };
        let repos = [
            repo("/s/a", Some("main"), Outcome::Updated { commits: 1 }),
            repo("/s/b", Some("main"), Outcome::UpToDate { ahead: 2 }),
            repo(
                "/s/c",
                Some("topic"),
                Outcome::Diverged {
                    ahead: 1,
                    behind: 3,
                },
            ),
            repo("/s/d", None, failed),
        ];
        assert_eq!(
            table(&repos, &cx),
            [
                "STATUS    BRANCH  DETAILS            REPOSITORY",
                "updated   main    1 commit           a",
                "diverged  topic   1 ahead, 3 behind  c",
                "failed    -       cannot fetch       d",
            ]
        );
        assert_eq!(
            summary_line(&Summary::new(&repos)),
            "4 repositories: 1 updated, 1 up to date, 1 diverged, 1 failed."
        );
        assert_eq!(
            error_lines(&repos, &cx),
            ["error: cannot fetch d:\n  fatal: one\n  two"]
        );
    }

    #[test]
    fn repositories_that_are_up_to_date_are_not_listed() {
        let cx = RenderContext {
            now: SystemTime::now(),
            current_dir: None,
            home: None,
        };
        let repos = [repo("/a", Some("main"), Outcome::UpToDate { ahead: 0 })];
        assert_eq!(table(&repos, &cx), Vec::<String>::new());
        assert_eq!(
            summary_line(&Summary::new(&repos)),
            "1 repository: 1 up to date."
        );
        assert_eq!(
            summary_line(&Summary::new(&[])),
            "No git repositories found."
        );
    }
}
