//! Asking which listed rows to delete.
//!
//! The flow is the same for every destructive command: delete everything,
//! edit the selection in a checklist, or cancel. Only the nouns differ, and
//! they come from a [`Wording`].

use std::io::{self, BufRead, Write};

use anyhow::Context;
use hx_core::human::format_size;

use super::text::plural;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllChoice {
    Yes,
    Edit,
    No,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Picked {
    Indices(Vec<usize>),
    Cancelled,
    Interrupted,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Selection {
    /// Indices into the listed rows, ascending.
    Delete(Vec<usize>),
    Cancelled,
    Interrupted,
}

pub trait Prompter {
    fn confirm_all(&mut self, count: usize, bytes: u64) -> anyhow::Result<AllChoice>;
    fn pick(&mut self, rows: &[String]) -> anyhow::Result<Picked>;
    fn confirm_selected(&mut self, count: usize, bytes: u64) -> anyhow::Result<bool>;
}

pub fn parse_all_choice(line: &str) -> AllChoice {
    match line.trim().to_ascii_lowercase().as_str() {
        "y" | "yes" => AllChoice::Yes,
        "e" | "edit" => AllChoice::Edit,
        _ => AllChoice::No,
    }
}

pub fn parse_yes(line: &str) -> bool {
    matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

/// Asks about the listed rows. `sizes[i]` is the size of `rows[i]`.
pub fn select_rows(
    prompter: &mut dyn Prompter,
    sizes: &[u64],
    rows: &[String],
) -> anyhow::Result<Selection> {
    let total: u64 = sizes.iter().sum();
    match prompter.confirm_all(sizes.len(), total)? {
        AllChoice::Yes => return Ok(Selection::Delete((0..sizes.len()).collect())),
        AllChoice::No => return Ok(Selection::Cancelled),
        AllChoice::Edit => {}
    }
    let mut indices = match prompter.pick(rows)? {
        Picked::Indices(indices) => indices,
        Picked::Cancelled => return Ok(Selection::Cancelled),
        Picked::Interrupted => return Ok(Selection::Interrupted),
    };
    if indices.is_empty() {
        return Ok(Selection::Cancelled);
    }
    indices.sort_unstable();
    let bytes: u64 = indices.iter().filter_map(|&index| sizes.get(index)).sum();
    if prompter.confirm_selected(indices.len(), bytes)? {
        Ok(Selection::Delete(indices))
    } else {
        Ok(Selection::Cancelled)
    }
}

/// The words of one command's questions.
#[derive(Debug, Clone, Copy)]
pub struct Wording {
    /// What happens to the selected rows, capitalised: `Delete`.
    pub verb: &'static str,
    /// One listed row: `directory`.
    pub one: &'static str,
    /// Several listed rows: `directories`.
    pub many: &'static str,
    /// Title of the checklist.
    pub pick: &'static str,
}

impl Wording {
    pub fn all_question(&self, count: usize, bytes: u64) -> String {
        format!(
            "{} all {} ({})? [y]es / [e]dit selection / [N]o: ",
            self.verb,
            plural(count, self.one, self.many),
            format_size(bytes),
        )
    }

    pub fn selected_question(&self, count: usize, bytes: u64) -> String {
        format!(
            "{} {} ({})? [y/N]: ",
            self.verb,
            plural(count, self.one, self.many),
            format_size(bytes),
        )
    }
}

pub struct TerminalPrompter {
    pub wording: Wording,
}

impl TerminalPrompter {
    fn ask_line(question: &str) -> io::Result<String> {
        let mut err = io::stderr().lock();
        write!(err, "{question}")?;
        err.flush()?;
        let mut line = String::new();
        io::stdin().lock().read_line(&mut line)?;
        Ok(line)
    }
}

impl Prompter for TerminalPrompter {
    fn confirm_all(&mut self, count: usize, bytes: u64) -> anyhow::Result<AllChoice> {
        let question = self.wording.all_question(count, bytes);
        let answer = Self::ask_line(&question).context("cannot ask for confirmation")?;
        Ok(parse_all_choice(&answer))
    }

    fn pick(&mut self, rows: &[String]) -> anyhow::Result<Picked> {
        let picked = inquire::MultiSelect::new(self.wording.pick, rows.to_vec())
            .with_all_selected_by_default()
            .with_page_size(15)
            .raw_prompt();
        match picked {
            Ok(items) => Ok(Picked::Indices(
                items.into_iter().map(|item| item.index).collect(),
            )),
            Err(inquire::InquireError::OperationCanceled) => Ok(Picked::Cancelled),
            Err(inquire::InquireError::OperationInterrupted) => Ok(Picked::Interrupted),
            Err(err) => Err(err).context("cannot show the checklist"),
        }
    }

    fn confirm_selected(&mut self, count: usize, bytes: u64) -> anyhow::Result<bool> {
        let question = self.wording.selected_question(count, bytes);
        let answer = Self::ask_line(&question).context("cannot ask for confirmation")?;
        Ok(parse_yes(&answer))
    }
}

#[cfg(test)]
mod tests;
