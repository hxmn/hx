//! `hx clean`: the pipeline of plan section 4.2.

mod prompt;
mod render;
mod report;

use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, SystemTime};

use hx_clean::{
    Artifact, GitCheck, RuleSet, ScanOptions, ScanWarning, SkipReason, Skipped, check_git,
    discover, measure, retain_older_than,
};

use crate::cli::{CleanArgs, usage_error};
use crate::config::Config;
use prompt::{Selection, TerminalPrompter};
use render::{RenderContext, plural};
use report::{Outcome, Report, ReportInput};

/// What happens after the listing.
#[derive(Debug, PartialEq, Eq)]
enum Mode {
    DryRun,
    DeleteAll,
    Interactive,
}

/// The mode table of plan 4.2. `Err` is a usage error message.
fn resolve_mode(
    dry_run: bool,
    yes: bool,
    json: bool,
    all_terminals: bool,
) -> Result<Mode, &'static str> {
    if dry_run {
        Ok(Mode::DryRun)
    } else if yes {
        Ok(Mode::DeleteAll)
    } else if json {
        Err("--json requires --dry-run or --yes")
    } else if all_terminals {
        Ok(Mode::Interactive)
    } else {
        Err("not running in a terminal: pass --dry-run to list or --yes to delete without asking")
    }
}

/// hx prompts only when stdin, stdout and stderr are all terminals.
fn all_terminals() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal() && io::stderr().is_terminal()
}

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
            match prompt::select(&mut TerminalPrompter, &artifacts, &table.rows)? {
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

/// A spinner on stderr, or a hidden one when `enabled` is false.
fn spinner(enabled: bool, message: String) -> indicatif::ProgressBar {
    if !enabled {
        return indicatif::ProgressBar::hidden();
    }
    let bar = indicatif::ProgressBar::new_spinner();
    bar.enable_steady_tick(Duration::from_millis(100));
    bar.set_message(message);
    bar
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
    fn dry_run_mode() {
        for terminal in [false, true] {
            for json in [false, true] {
                assert_eq!(resolve_mode(true, false, json, terminal), Ok(Mode::DryRun));
            }
        }
    }

    #[test]
    fn yes_mode() {
        for terminal in [false, true] {
            for json in [false, true] {
                assert_eq!(
                    resolve_mode(false, true, json, terminal),
                    Ok(Mode::DeleteAll)
                );
            }
        }
    }

    #[test]
    fn terminal_without_flags_is_interactive() {
        assert_eq!(
            resolve_mode(false, false, false, true),
            Ok(Mode::Interactive)
        );
    }

    #[test]
    fn no_terminal_without_flags_is_usage_error() {
        let message = resolve_mode(false, false, false, false).unwrap_err();
        assert!(
            message.starts_with("not running in a terminal"),
            "{message}"
        );
    }

    #[test]
    fn json_without_mode_flag_is_usage_error() {
        for terminal in [false, true] {
            assert_eq!(
                resolve_mode(false, false, true, terminal),
                Err("--json requires --dry-run or --yes")
            );
        }
    }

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
