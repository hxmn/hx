//! Asking which directories to delete (plan 4.5).

use std::io::{self, BufRead, Write};

use hx_clean::Artifact;
use hx_core::human::format_size;

use super::render::plural;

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
    /// Indices into the artifact list, ascending.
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

/// The flow of section 4.5. `rows[i]` is the table row of `artifacts[i]`.
pub fn select(
    prompter: &mut dyn Prompter,
    artifacts: &[Artifact],
    rows: &[String],
) -> anyhow::Result<Selection> {
    let total: u64 = artifacts.iter().map(|a| a.size_bytes).sum();
    match prompter.confirm_all(artifacts.len(), total)? {
        AllChoice::Yes => return Ok(Selection::Delete((0..artifacts.len()).collect())),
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
    let bytes: u64 = indices.iter().map(|&i| artifacts[i].size_bytes).sum();
    if prompter.confirm_selected(indices.len(), bytes)? {
        Ok(Selection::Delete(indices))
    } else {
        Ok(Selection::Cancelled)
    }
}

pub struct TerminalPrompter;

impl TerminalPrompter {
    fn ask(question: &str) -> io::Result<String> {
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
        let question = format!(
            "Delete all {} ({})? [y]es / [e]dit selection / [N]o: ",
            plural(count, "directory", "directories"),
            format_size(bytes),
        );
        Ok(parse_all_choice(&Self::ask(&question)?))
    }

    fn pick(&mut self, rows: &[String]) -> anyhow::Result<Picked> {
        let picked = inquire::MultiSelect::new("Select directories to delete", rows.to_vec())
            .with_all_selected_by_default()
            .with_page_size(15)
            .raw_prompt();
        match picked {
            Ok(items) => Ok(Picked::Indices(
                items.into_iter().map(|item| item.index).collect(),
            )),
            Err(inquire::InquireError::OperationCanceled) => Ok(Picked::Cancelled),
            Err(inquire::InquireError::OperationInterrupted) => Ok(Picked::Interrupted),
            Err(err) => Err(err.into()),
        }
    }

    fn confirm_selected(&mut self, count: usize, bytes: u64) -> anyhow::Result<bool> {
        let question = format!(
            "Delete {} ({})? [y/N]: ",
            plural(count, "directory", "directories"),
            format_size(bytes),
        );
        Ok(parse_yes(&Self::ask(&question)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Returns pre-set answers and records what it was asked.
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

    fn artifacts() -> (Vec<Artifact>, Vec<String>) {
        let artifacts: Vec<Artifact> = [100, 20, 4]
            .iter()
            .enumerate()
            .map(|(i, &size)| Artifact {
                path: PathBuf::from(format!("/p{i}/target")),
                dir_name: "target".into(),
                rule: "rust".into(),
                project: PathBuf::from(format!("/p{i}")),
                last_modified: None,
                size_bytes: size,
            })
            .collect();
        let rows = (0..artifacts.len()).map(|i| format!("row {i}")).collect();
        (artifacts, rows)
    }

    fn run(prompter: &mut Scripted) -> Selection {
        let (artifacts, rows) = artifacts();
        select(prompter, &artifacts, &rows).unwrap()
    }

    #[test]
    fn parse_all_choice_answers() {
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
    fn parse_yes_answers() {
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
}
