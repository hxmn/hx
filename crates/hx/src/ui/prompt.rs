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
mod tests {
    use super::*;

    #[derive(Default)]
    struct Scripted {
        all: Option<AllChoice>,
        picked: Option<Picked>,
        confirm: Option<bool>,
        asked_all: Option<(usize, u64)>,
        asked_selected: Option<(usize, u64)>,
        picked_rows: Option<Vec<String>>,
    }

    impl Prompter for Scripted {
        fn confirm_all(&mut self, count: usize, bytes: u64) -> anyhow::Result<AllChoice> {
            self.asked_all = Some((count, bytes));
            Ok(self.all.take().expect("confirm_all not scripted"))
        }

        fn pick(&mut self, rows: &[String]) -> anyhow::Result<Picked> {
            self.picked_rows = Some(rows.to_vec());
            Ok(self.picked.take().expect("pick not scripted"))
        }

        fn confirm_selected(&mut self, count: usize, bytes: u64) -> anyhow::Result<bool> {
            self.asked_selected = Some((count, bytes));
            Ok(self.confirm.take().expect("confirm_selected not scripted"))
        }
    }

    fn run(prompter: &mut Scripted) -> Selection {
        let sizes = [100, 20, 4];
        let rows: Vec<String> = (0..sizes.len()).map(|i| format!("row {i}")).collect();
        select_rows(prompter, &sizes, &rows).unwrap()
    }

    #[test]
    fn only_yes_and_edit_do_something() {
        for (line, expected) in [
            ("y\n", AllChoice::Yes),
            ("Y", AllChoice::Yes),
            (" yes \n", AllChoice::Yes),
            ("e", AllChoice::Edit),
            ("EDIT\n", AllChoice::Edit),
            ("", AllChoice::No),
            ("\n", AllChoice::No),
            ("n", AllChoice::No),
            ("maybe", AllChoice::No),
        ] {
            assert_eq!(parse_all_choice(line), expected, "line = {line:?}");
        }
    }

    #[test]
    fn only_y_and_yes_confirm() {
        for (line, expected) in [
            ("y\n", true),
            ("Y", true),
            (" yes \n", true),
            ("e", false),
            ("EDIT", false),
            ("", false),
            ("n", false),
            ("maybe", false),
        ] {
            assert_eq!(parse_yes(line), expected, "line = {line:?}");
        }
    }

    #[test]
    fn yes_selects_everything() {
        let mut prompter = Scripted {
            all: Some(AllChoice::Yes),
            ..Default::default()
        };
        assert_eq!(run(&mut prompter), Selection::Delete(vec![0, 1, 2]));
        assert_eq!(prompter.asked_all, Some((3, 124)));
        assert!(prompter.picked_rows.is_none());
    }

    #[test]
    fn no_cancels() {
        let mut prompter = Scripted {
            all: Some(AllChoice::No),
            ..Default::default()
        };
        assert_eq!(run(&mut prompter), Selection::Cancelled);
        assert!(prompter.picked_rows.is_none());
    }

    #[test]
    fn edit_then_confirm_selects_picked() {
        let mut prompter = Scripted {
            all: Some(AllChoice::Edit),
            picked: Some(Picked::Indices(vec![2, 0])),
            confirm: Some(true),
            ..Default::default()
        };
        assert_eq!(run(&mut prompter), Selection::Delete(vec![0, 2]));
        assert_eq!(prompter.asked_selected, Some((2, 104)));
        assert_eq!(
            prompter.picked_rows,
            Some(vec!["row 0".into(), "row 1".into(), "row 2".into()])
        );
    }

    #[test]
    fn edit_then_decline_cancels() {
        let mut prompter = Scripted {
            all: Some(AllChoice::Edit),
            picked: Some(Picked::Indices(vec![1])),
            confirm: Some(false),
            ..Default::default()
        };
        assert_eq!(run(&mut prompter), Selection::Cancelled);
        assert_eq!(prompter.asked_selected, Some((1, 20)));
    }

    #[test]
    fn edit_with_nothing_picked_cancels() {
        let mut prompter = Scripted {
            all: Some(AllChoice::Edit),
            picked: Some(Picked::Indices(vec![])),
            ..Default::default()
        };
        assert_eq!(run(&mut prompter), Selection::Cancelled);
        assert!(prompter.asked_selected.is_none());
    }

    #[test]
    fn edit_cancelled_with_esc_cancels() {
        let mut prompter = Scripted {
            all: Some(AllChoice::Edit),
            picked: Some(Picked::Cancelled),
            ..Default::default()
        };
        assert_eq!(run(&mut prompter), Selection::Cancelled);
        assert!(prompter.asked_selected.is_none());
    }

    #[test]
    fn edit_interrupted_is_interrupted() {
        let mut prompter = Scripted {
            all: Some(AllChoice::Edit),
            picked: Some(Picked::Interrupted),
            ..Default::default()
        };
        assert_eq!(run(&mut prompter), Selection::Interrupted);
        assert!(prompter.asked_selected.is_none());
    }

    #[test]
    fn wording_builds_both_questions() {
        let directories = Wording {
            verb: "Delete",
            one: "directory",
            many: "directories",
            pick: "Select directories to delete",
        };
        assert_eq!(
            directories.all_question(3, 2048),
            "Delete all 3 directories (2.0 KiB)? [y]es / [e]dit selection / [N]o: "
        );
        assert_eq!(
            directories.selected_question(1, 512),
            "Delete 1 directory (512 B)? [y/N]: "
        );
        let items = Wording {
            verb: "Delete",
            one: "item",
            many: "items",
            pick: "Select items to delete",
        };
        assert_eq!(
            items.all_question(1, 0),
            "Delete all 1 item (0 B)? [y]es / [e]dit selection / [N]o: "
        );
        assert_eq!(
            items.selected_question(2, 1024),
            "Delete 2 items (1.0 KiB)? [y/N]: "
        );
        let files = Wording {
            verb: "Symlink",
            one: "file",
            many: "files",
            pick: "Select files to replace with symlinks",
        };
        assert_eq!(
            files.all_question(2, 0),
            "Symlink all 2 files (0 B)? [y]es / [e]dit selection / [N]o: "
        );
        assert_eq!(
            files.selected_question(1, 0),
            "Symlink 1 file (0 B)? [y/N]: "
        );
    }
}
