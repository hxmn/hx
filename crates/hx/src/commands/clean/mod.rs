//! `hx clean`: lists regenerable directories and deletes the confirmed ones.

mod render;
mod report;

use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::SystemTime;

use anyhow::Context;
use hx_clean::{
    Artifact, GitCheck, RuleSet, ScanOptions, SkipReason, Skipped, Warning, check_git, measure,
    retain_older_than, scan,
};

use super::{canonicalize, default_excludes};
use crate::cli::{CleanArgs, usage_error};
use crate::config::Config;
use crate::ui::mode::{RunMode, is_interactive, resolve_run_mode};
use crate::ui::progress::start_spinner;
use crate::ui::prompt::{self, Selection, TerminalPrompter, Wording};
use crate::ui::text::{RenderContext, error_chain, plural};
use report::{Outcome, Report, ReportInput};

const WORDING: Wording = Wording {
    verb: "Delete",
    one: "directory",
    many: "directories",
    pick: "Select directories to delete",
};

pub fn run(args: &CleanArgs, config: &Config) -> anyhow::Result<ExitCode> {
    let mode = resolve_run_mode(args.dry_run, args.yes, args.json, is_interactive())
        .unwrap_or_else(|message| usage_error(message));
    let human = !args.json;
    let show_progress = human && io::stderr().is_terminal();

    let rules = RuleSet::from_config(&config.clean)?;
    let roots = if args.paths.is_empty() {
        vec![std::env::current_dir().context("cannot find the current directory")?]
    } else {
        args.paths.clone()
    };
    let options = ScanOptions {
        hidden: args.hidden,
        exclude: default_excludes(),
    };
    let progress = start_spinner(show_progress, "Scanning for projects…".to_string());
    let found = scan(&roots, &rules, &options);
    progress.finish_and_clear();
    let found = found?;

    let now = SystemTime::now();
    let mut artifacts = found.artifacts;
    if let Some(min_age) = args.older_than {
        retain_older_than(&mut artifacts, now, min_age);
    }
    let progress = start_spinner(
        show_progress,
        format!(
            "Measuring {}…",
            plural(artifacts.len(), "directory", "directories")
        ),
    );
    let GitCheck {
        kept: mut artifacts,
        skipped,
        git_missing,
    } = check_git(artifacts);
    measure(&mut artifacts);
    progress.finish_and_clear();
    sort(&mut artifacts);

    let current_dir = std::env::current_dir().ok().and_then(canonicalize);
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .and_then(canonicalize);
    let cx = RenderContext {
        now,
        current_dir: current_dir.as_deref(),
        home: home.as_deref(),
    };

    let table = render::table(&artifacts, &cx);
    if human {
        if artifacts.is_empty() {
            println!("Nothing to clean.");
            print_notes(&skipped, git_missing, &found.warnings, &cx);
            return Ok(ExitCode::SUCCESS);
        }
        println!("{}", table.header);
        for row in &table.rows {
            println!("{row}");
        }
        println!();
        println!("{}", render::found_line(&artifacts));
        print_notes(&skipped, git_missing, &found.warnings, &cx);
    }

    let selected: Vec<usize> = match mode {
        RunMode::DryRun => Vec::new(),
        RunMode::DeleteAll => (0..artifacts.len()).collect(),
        RunMode::Interactive => {
            io::stdout().flush().context("cannot write to stdout")?;
            let sizes: Vec<u64> = artifacts.iter().map(|a| a.size_bytes).collect();
            let mut prompter = TerminalPrompter { wording: WORDING };
            match prompt::select_rows(&mut prompter, &sizes, &table.rows)? {
                Selection::Delete(indices) => indices,
                Selection::Cancelled => {
                    println!("Nothing deleted.");
                    return Ok(ExitCode::SUCCESS);
                }
                Selection::Interrupted => return Ok(ExitCode::from(130)),
            }
        }
    };

    let mut outcomes = vec![Outcome::WouldDelete; artifacts.len()];
    let progress = start_spinner(show_progress, String::new());
    for (done, &index) in selected.iter().enumerate() {
        let artifact = &artifacts[index];
        progress.set_message(format!(
            "Deleting {}/{}: {}",
            done + 1,
            selected.len(),
            cx.path(&artifact.path)
        ));
        outcomes[index] = match hx_clean::delete(artifact) {
            Ok(()) => Outcome::Deleted,
            Err(err) => {
                let reason = error_chain(&err);
                if human {
                    progress.suspend(|| {
                        eprintln!("error: cannot delete {}: {reason}", cx.path(&artifact.path));
                    });
                }
                Outcome::Failed(reason)
            }
        };
    }
    progress.finish_and_clear();

    let report = Report::new(&ReportInput {
        dry_run: mode == RunMode::DryRun,
        roots: &found.roots,
        git_missing,
        artifacts: &artifacts,
        outcomes: &outcomes,
        skipped: &skipped,
        warnings: &found.warnings,
        now,
    });
    if human {
        if mode == RunMode::DryRun {
            println!("Dry run: nothing deleted.");
        } else {
            let summary = &report.summary;
            println!(
                "{}",
                render::deleted_line(summary.deleted, summary.deleted_bytes, summary.failed)
            );
        }
    } else {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).context("cannot write the report")?
        );
    }
    Ok(if report.summary.failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

fn sort(artifacts: &mut [Artifact]) {
    artifacts.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.path.cmp(&b.path))
    });
}

fn print_notes(skipped: &[Skipped], git_missing: bool, warnings: &[Warning], cx: &RenderContext) {
    for skip in skipped {
        let path = cx.path(&skip.artifact.path);
        match &skip.reason {
            SkipReason::GitTracked => {
                eprintln!("note: skipped {path}: contains files tracked by git");
            }
            SkipReason::GitCheckFailed(detail) => {
                eprintln!("note: skipped {path}: git check failed: {detail}");
            }
        }
    }
    if git_missing {
        eprintln!("warning: git not found; directories were not checked for tracked files");
    }
    if !warnings.is_empty() {
        eprintln!(
            "warning: {} could not be read",
            plural(warnings.len(), "directory", "directories")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sort_is_largest_first_then_path() {
        let artifact = |path: &str, size| Artifact {
            path: PathBuf::from(path),
            dir_name: "target".into(),
            rule: "rust".into(),
            project: PathBuf::from("/"),
            last_modified: None,
            size_bytes: size,
        };
        let mut artifacts = vec![artifact("/b", 1), artifact("/c", 5), artifact("/a", 1)];
        sort(&mut artifacts);
        let paths: Vec<_> = artifacts.iter().map(|a| a.path.to_str().unwrap()).collect();
        assert_eq!(paths, ["/c", "/a", "/b"]);
    }
}
