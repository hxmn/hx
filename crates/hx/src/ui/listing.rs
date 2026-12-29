//! The listing a destructive command prints, and the choice that follows it.

use std::io::{self, Write};
use std::ops::ControlFlow;
use std::process::ExitCode;

use anyhow::Context;

use super::mode::RunMode;
use super::prompt::{self, Selection, TerminalPrompter, Wording};

pub struct Table {
    pub header: String,
    /// One row per listed thing, in the same order.
    pub rows: Vec<String>,
}

impl Table {
    /// Prints the table, an empty line and `found_line`.
    pub fn print(&self, found_line: &str) {
        println!("{}", self.header);
        for row in &self.rows {
            println!("{row}");
        }
        println!("\n{found_line}");
    }
}

/// The width of a column: that of its widest cell, or of its header.
pub fn column_width<'a>(header: &str, cells: impl Iterator<Item = &'a String>) -> usize {
    let widths = cells.map(|cell| cell.chars().count());
    widths.max().unwrap_or(0).max(header.len())
}

/// The rows to act on, or the exit code when the user stops the run.
/// `sizes[i]` is the size of `rows[i]`.
pub fn choose_rows(
    mode: &RunMode,
    wording: Wording,
    sizes: &[u64],
    rows: &[String],
    cancelled_line: &str,
) -> anyhow::Result<ControlFlow<ExitCode, Vec<usize>>> {
    match mode {
        RunMode::DryRun => return Ok(ControlFlow::Continue(Vec::new())),
        RunMode::DeleteAll => return Ok(ControlFlow::Continue((0..rows.len()).collect())),
        RunMode::Interactive => {}
    }
    io::stdout().flush().context("cannot write to stdout")?;
    let mut prompter = TerminalPrompter { wording };
    Ok(match prompt::select_rows(&mut prompter, sizes, rows)? {
        Selection::Delete(indices) => ControlFlow::Continue(indices),
        Selection::Cancelled => {
            println!("{cancelled_line}");
            ControlFlow::Break(ExitCode::SUCCESS)
        }
        Selection::Interrupted => ControlFlow::Break(ExitCode::from(130)),
    })
}
