//! `hx pull`: find repositories, fetch them, fast-forward their branches
//! (ADR-0011).

mod render;
mod report;

use std::io::{self, IsTerminal};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

use anyhow::Context;
use hx_pull::{PullOptions, ScanOptions, Warning, pull_all, scan};

use super::{canonicalize, default_excludes};
use crate::cli::PullArgs;
use crate::ui::progress::start_spinner;
use crate::ui::text::{RenderContext, plural};
use report::{Report, Summary};

#[cfg(test)]
pub use report::DOCUMENTED_NAMES as REPORT_NAMES;

pub fn run(args: &PullArgs) -> anyhow::Result<ExitCode> {
    let show_progress = !args.json && io::stderr().is_terminal();
    let roots = if args.paths.is_empty() {
        vec![std::env::current_dir().context("cannot find the current directory")?]
    } else {
        args.paths.clone()
    };
    let options = ScanOptions {
        hidden: args.hidden,
        exclude: default_excludes(),
    };
    let progress = start_spinner(show_progress, "Searching for repositories…".to_string());
    let found = scan(&roots, &options);
    progress.finish_and_clear();
    let found = found?;

    let total = found.repositories.len();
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
        let progress = start_spinner(show_progress, message(0));
        let done = AtomicUsize::new(0);
        let options = PullOptions {
            fetch_only: args.fetch_only,
        };
        let repos = pull_all(&found.repositories, options, &|| {
            progress.set_message(message(done.fetch_add(1, Ordering::Relaxed) + 1));
        });
        progress.finish_and_clear();
        repos?
    };

    let summary = Summary::new(&repos);
    let failed = summary.failed > 0 || (summary.diverged > 0 && !args.fetch_only);
    if args.json {
        let report = Report::new(args.fetch_only, &found, &repos, summary);
        println!(
            "{}",
            serde_json::to_string_pretty(&report).context("cannot write the report")?
        );
    } else {
        let current_dir = std::env::current_dir().ok().and_then(canonicalize);
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .and_then(canonicalize);
        let cx = RenderContext {
            now: SystemTime::now(),
            current_dir: current_dir.as_deref(),
            home: home.as_deref(),
        };
        let table = render::table(&repos, &cx);
        for line in &table {
            println!("{line}");
        }
        if !table.is_empty() {
            println!();
        }
        println!("{}", render::summary_line(&summary));
        for error in render::error_lines(&repos, &cx) {
            eprintln!("{error}");
        }
        print_warnings(&found.warnings);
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
