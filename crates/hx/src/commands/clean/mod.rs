//! `hx clean`: lists regenerable directories and deletes the confirmed ones.

mod render;
mod report;

use std::ops::ControlFlow;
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
use crate::ui::listing::choose_rows;
use crate::ui::mode::{RunMode, is_interactive, resolve_run_mode};
use crate::ui::output::{Output, exit_code, print_json};
use crate::ui::prompt::Wording;
use crate::ui::text::{RenderContext, error_chain, plural};
use report::{Outcome, Report, ReportInput};

const WORDING: Wording = Wording {
    verb: "Delete",
    one: "directory",
    many: "directories",
    pick: "Select directories to delete",
};

struct Found {
    roots: Vec<PathBuf>,
    artifacts: Vec<Artifact>,
    skipped: Vec<Skipped>,
    git_missing: bool,
    warnings: Vec<Warning>,
    now: SystemTime,
}

pub fn run(args: &CleanArgs, config: &Config) -> anyhow::Result<ExitCode> {
    let mode = resolve_run_mode(args.dry_run, args.yes, args.json, is_interactive())
        .unwrap_or_else(|message| usage_error(message));
    let output = Output::new(args.json);
    let found = find_artifacts(args, config, output)?;
    let artifacts = &found.artifacts;

    let current_dir = std::env::current_dir().ok().and_then(canonicalize);
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .and_then(canonicalize);
    let cx = RenderContext {
        now: found.now,
        current_dir: current_dir.as_deref(),
        home: home.as_deref(),
    };

    let table = render::table(artifacts, &cx);
    if output.human {
        if artifacts.is_empty() {
            println!("Nothing to clean.");
            print_notes(&found, &cx);
            return Ok(ExitCode::SUCCESS);
        }
        table.print(&render::found_line(artifacts));
        print_notes(&found, &cx);
    }

    let sizes: Vec<u64> = artifacts.iter().map(|a| a.size_bytes).collect();
    let selected = match choose_rows(&mode, WORDING, &sizes, &table.rows, "Nothing deleted.")? {
        ControlFlow::Continue(selected) => selected,
        ControlFlow::Break(code) => return Ok(code),
    };
    let outcomes = delete_selected(artifacts, &selected, output, &cx);

    let report = Report::new(&ReportInput {
        dry_run: mode == RunMode::DryRun,
        roots: &found.roots,
        git_missing: found.git_missing,
        artifacts,
        outcomes: &outcomes,
        skipped: &found.skipped,
        warnings: &found.warnings,
        now: found.now,
    });
    let summary = &report.summary;
    if !output.human {
        print_json(&report)?;
    } else if mode == RunMode::DryRun {
        println!("Dry run: nothing deleted.");
    } else {
        println!(
            "{}",
            render::deleted_line(summary.deleted, summary.deleted_bytes, summary.failed)
        );
    }
    Ok(exit_code(summary.failed))
}

fn find_artifacts(args: &CleanArgs, config: &Config, output: Output) -> anyhow::Result<Found> {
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
    let progress = output.start_spinner("Scanning for projects…".to_string());
    let scanned = scan(&roots, &rules, &options);
    progress.finish_and_clear();
    let mut scanned = scanned?;

    let now = SystemTime::now();
    if let Some(min_age) = args.older_than {
        retain_older_than(&mut scanned.artifacts, now, min_age);
    }
    let progress = output.start_spinner(format!(
        "Measuring {}…",
        plural(scanned.artifacts.len(), "directory", "directories")
    ));
    let GitCheck {
        kept: mut artifacts,
        skipped,
        git_missing,
    } = check_git(scanned.artifacts, |artifact| &artifact.path);
    measure(&mut artifacts);
    progress.finish_and_clear();
    sort(&mut artifacts);
    Ok(Found {
        roots: scanned.roots,
        artifacts,
        skipped,
        git_missing,
        warnings: scanned.warnings,
        now,
    })
}

fn delete_selected(
    artifacts: &[Artifact],
    selected: &[usize],
    output: Output,
    cx: &RenderContext,
) -> Vec<Outcome> {
    let mut outcomes = vec![Outcome::WouldDelete; artifacts.len()];
    let progress = output.start_spinner(String::new());
    for (done, &index) in selected.iter().enumerate() {
        let (Some(artifact), Some(outcome)) = (artifacts.get(index), outcomes.get_mut(index))
        else {
            continue;
        };
        let shown = cx.path(&artifact.path);
        progress.set_message(format!("Deleting {}/{}: {shown}", done + 1, selected.len()));
        *outcome = match hx_clean::delete(artifact) {
            Ok(()) => Outcome::Deleted,
            Err(err) => {
                let reason = error_chain(&err);
                output.print_row_error(&progress, &format!("cannot delete {shown}: {reason}"));
                Outcome::Failed(reason)
            }
        };
    }
    progress.finish_and_clear();
    outcomes
}

fn sort(artifacts: &mut [Artifact]) {
    artifacts.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.path.cmp(&b.path))
    });
}

fn print_notes(found: &Found, cx: &RenderContext) {
    for skip in &found.skipped {
        let path = cx.path(&skip.path);
        match &skip.reason {
            SkipReason::GitTracked => {
                eprintln!("note: skipped {path}: contains files tracked by git");
            }
            SkipReason::GitCheckFailed(detail) => {
                eprintln!("note: skipped {path}: git check failed: {detail}");
            }
        }
    }
    if found.git_missing {
        eprintln!("warning: git not found; directories were not checked for tracked files");
    }
    if !found.warnings.is_empty() {
        eprintln!(
            "warning: {} could not be read",
            plural(found.warnings.len(), "directory", "directories")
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
