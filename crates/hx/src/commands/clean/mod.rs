//! `hx clean`: the pipeline of plan section 4.2.

mod render;
mod report;

use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::SystemTime;

use hx_clean::{
    Artifact, GitCheck, RuleSet, ScanOptions, ScanWarning, SkipReason, Skipped, check_git,
    discover, measure, retain_older_than,
};

use crate::cli::{CleanArgs, usage_error};
use crate::config::Config;
use crate::ui::mode::{Mode, all_terminals, resolve_mode};
use crate::ui::progress::spinner;
use crate::ui::prompt::{self, Selection, TerminalPrompter, Wording};
use crate::ui::text::{RenderContext, plural};
use report::{Outcome, Report, ReportInput};

/// The words of the questions `hx clean` asks.
const WORDING: Wording = Wording {
    verb: "Delete",
    one: "directory",
    many: "directories",
    pick: "Select directories to delete",
};

pub fn run(args: &CleanArgs, config: &Config) -> anyhow::Result<ExitCode> {
    let mode = resolve_mode(args.dry_run, args.yes, args.json, all_terminals())
        .unwrap_or_else(|message| usage_error(message));
    // With --json, stdout carries only the report and stderr only fatal
    // errors.
    let human = !args.json;
    let show_progress = human && io::stderr().is_terminal();

    let rules = RuleSet::from_config(&config.clean)?;
    let roots = if args.paths.is_empty() {
        vec![std::env::current_dir()?]
    } else {
        args.paths.clone()
    };
    let opts = ScanOptions {
        hidden: args.hidden,
        exclude: default_excludes(),
    };
    let progress = spinner(show_progress, "Scanning for projects…".to_string());
    let discovery = discover(&roots, &rules, &opts);
    progress.finish_and_clear();
    let discovery = discovery?;

    let now = SystemTime::now();
    let mut artifacts = discovery.artifacts;
    if let Some(min_age) = args.older_than {
        retain_older_than(&mut artifacts, now, min_age);
    }
    let progress = spinner(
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

    let cwd = std::env::current_dir().ok().and_then(canonical);
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .and_then(canonical);
    let ctx = RenderContext {
        now,
        cwd: cwd.as_deref(),
        home: home.as_deref(),
    };

    let table = render::table(&artifacts, &ctx);
    if human {
        if artifacts.is_empty() {
            println!("Nothing to clean.");
            print_notes(&skipped, git_missing, &discovery.warnings, &ctx);
            return Ok(ExitCode::SUCCESS);
        }
        println!("{}", table.header);
        for row in &table.rows {
            println!("{row}");
        }
        println!();
        println!("{}", render::found_line(&artifacts));
        print_notes(&skipped, git_missing, &discovery.warnings, &ctx);
    }

    let selected: Vec<usize> = match mode {
        Mode::DryRun => Vec::new(),
        Mode::DeleteAll => (0..artifacts.len()).collect(),
        Mode::Interactive => {
            io::stdout().flush()?;
            let sizes: Vec<u64> = artifacts.iter().map(|a| a.size_bytes).collect();
            let mut prompter = TerminalPrompter { wording: WORDING };
            match prompt::select(&mut prompter, &sizes, &table.rows)? {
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
    let progress = spinner(show_progress, String::new());
    for (done, &index) in selected.iter().enumerate() {
        let artifact = &artifacts[index];
        progress.set_message(format!(
            "Deleting {}/{}: {}",
            done + 1,
            selected.len(),
            ctx.path(&artifact.path)
        ));
        outcomes[index] = match hx_clean::delete(artifact) {
            Ok(()) => Outcome::Deleted,
            Err(err) => {
                if human {
                    progress.suspend(|| {
                        eprintln!("error: cannot delete {}: {err}", ctx.path(&artifact.path));
                    });
                }
                Outcome::Failed(err.to_string())
            }
        };
    }
    progress.finish_and_clear();

    let report = Report::new(&ReportInput {
        dry_run: mode == Mode::DryRun,
        roots: &discovery.roots,
        git_missing,
        artifacts: &artifacts,
        outcomes: &outcomes,
        skipped: &skipped,
        warnings: &discovery.warnings,
        now,
    });
    if human {
        if mode == Mode::DryRun {
            println!("Dry run: nothing deleted.");
        } else {
            let summary = &report.summary;
            println!(
                "{}",
                render::deleted_line(summary.deleted, summary.deleted_bytes, summary.failed)
            );
        }
    } else {
        println!("{}", serde_json::to_string_pretty(&report)?);
    }
    Ok(if report.summary.failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

/// Largest first; ties by path.
fn sort(artifacts: &mut [Artifact]) {
    artifacts.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.path.cmp(&b.path))
    });
}

fn canonical(path: PathBuf) -> Option<PathBuf> {
    fs::canonicalize(path).ok()
}

/// Paths never entered: `~/Library` on macOS, which holds application data
/// rather than projects.
fn default_excludes() -> Vec<PathBuf> {
    if !cfg!(target_os = "macos") {
        return Vec::new();
    }
    std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join("Library"))
        .and_then(canonical)
        .into_iter()
        .collect()
}

fn print_notes(
    skipped: &[Skipped],
    git_missing: bool,
    warnings: &[ScanWarning],
    ctx: &RenderContext,
) {
    for skip in skipped {
        let path = ctx.path(&skip.artifact.path);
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
