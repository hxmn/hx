//! Where a command's results, progress and errors go.

use std::io::{self, IsTerminal};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::Context;
use indicatif::ProgressBar;
use serde::Serialize;

/// Which channels a run uses.
#[derive(Debug, Clone, Copy)]
pub struct Output {
    /// Print lines for people rather than one JSON report.
    pub human: bool,
    /// Show a spinner on stderr.
    pub show_progress: bool,
}

impl Output {
    pub fn new(json: bool) -> Self {
        let human = !json;
        Self {
            human,
            show_progress: human && io::stderr().is_terminal(),
        }
    }

    /// A spinner on stderr, or a hidden one when nobody would see it.
    pub fn start_spinner(self, message: String) -> ProgressBar {
        if !self.show_progress {
            return ProgressBar::hidden();
        }
        let bar = ProgressBar::new_spinner();
        bar.enable_steady_tick(Duration::from_millis(100));
        bar.set_message(message);
        bar
    }

    /// Prints an error about one row without breaking the spinner. A JSON
    /// report carries the error itself.
    pub fn print_row_error(self, progress: &ProgressBar, message: &str) {
        if self.human {
            progress.suspend(|| eprintln!("error: {message}"));
        }
    }
}

pub fn print_json(report: &impl Serialize) -> anyhow::Result<()> {
    let json = serde_json::to_string_pretty(report).context("cannot write the report")?;
    println!("{json}");
    Ok(())
}

/// The exit code of a run in which `failed` rows could not be handled.
pub fn exit_code(failed: usize) -> ExitCode {
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
