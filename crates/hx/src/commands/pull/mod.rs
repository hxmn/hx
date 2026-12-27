//! `hx pull`: find repositories, fetch them, fast-forward their branches
//! (ADR-0011).

mod render;
mod report;

use std::io::{self, IsTerminal};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

use hx_pull::{PullOptions, ScanOptions, Warning, discover, pull_all};

use super::{canonicalize, default_excludes};
use crate::cli::PullArgs;
use crate::ui::progress::spinner;
use crate::ui::text::{RenderContext, plural};
use report::{Report, Summary};

#[cfg(test)]
pub use report::NAMES as REPORT_NAMES;

pub fn run(args: &PullArgs) -> anyhow::Result<ExitCode> {
    // With --json, stdout carries only the report and stderr only fatal
    // errors.
    let show_progress = !args.json && io::stderr().is_terminal();
    let roots = if args.paths.is_empty() {
        vec![std::env::current_dir()?]
    } else {
        args.paths.clone()
    };
    let opts = ScanOptions {
        hidden: args.hidden,
        exclude: default_excludes(),
    };
    let progress = spinner(show_progress, "Searching for repositories…".to_string());
    let discovery = discover(&roots, &opts);
    progress.finish_and_clear();
    let discovery = discovery?;

    let total = discovery.repos.len();
    let repos = if total == 0 {
        Vec::new()
    } else {
        let verb = if args.fetch_only {
            "Fetching"
        } else {
            "Pulling"
        };
        let message = |done: usize| {
            let all = plural(total, "repository", "repositories");
            format!("{verb} {all}, {done} done…")
        };
        let progress = spinner(show_progress, message(0));
        let done = AtomicUsize::new(0);
        let opts = PullOptions {
            fetch_only: args.fetch_only,
        };
        let repos = pull_all(&discovery.repos, opts, &|| {
            progress.set_message(message(done.fetch_add(1, Ordering::Relaxed) + 1));
        });
        progress.finish_and_clear();
        repos?
    };

    let summary = Summary::new(&repos);
    // Nothing was going to be pulled with --fetch-only, so a branch that
    // cannot be is no failure there.
    let failed = summary.failed > 0 || (summary.diverged > 0 && !args.fetch_only);
    if args.json {
        let report = Report::new(args.fetch_only, &discovery, &repos, summary);
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        let cwd = std::env::current_dir().ok().and_then(canonicalize);
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .and_then(canonicalize);
        let ctx = RenderContext {
            now: SystemTime::now(),
            cwd: cwd.as_deref(),
            home: home.as_deref(),
        };
        let table = render::table(&repos, &ctx);
        for line in &table {
            println!("{line}");
        }
        if !table.is_empty() {
            println!();
        }
        println!("{}", render::summary_line(&summary));
        for error in render::errors(&repos, &ctx) {
            eprintln!("{error}");
        }
        print_warnings(&discovery.warnings);
    }
    Ok(if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

fn print_warnings(warnings: &[Warning]) {
    if !warnings.is_empty() {
        eprintln!(
            "warning: {} could not be read",
            plural(warnings.len(), "directory", "directories")
        );
    }
}
