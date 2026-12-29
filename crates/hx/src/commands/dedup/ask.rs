use std::path::{Path, PathBuf};

use anyhow::Context;

/// One answer to a directory question.
#[derive(Debug, PartialEq, Eq)]
pub enum DirAnswer {
    Dir(PathBuf),
    Cancelled,
    Interrupted,
}

pub trait AskDir {
    fn ask_dir(&mut self, question: &str) -> anyhow::Result<DirAnswer>;
}

/// The directories to work on, once complete.
#[derive(Debug, PartialEq, Eq)]
pub enum DedupDirs {
    Complete {
        duplicates: PathBuf,
        originals: Vec<PathBuf>,
    },
    /// A directory is missing and there is no one to ask.
    Missing,
    Cancelled,
    Interrupted,
}

pub const DUPLICATES_QUESTION: &str = "Directory with duplicates:";
pub const ORIGINALS_QUESTION: &str = "Directory with originals:";

/// Fills in what the flags left out by asking, when `asker` is given.
pub fn ask_missing_dirs(
    duplicates: Option<PathBuf>,
    originals: Vec<PathBuf>,
    asker: Option<&mut dyn AskDir>,
) -> anyhow::Result<DedupDirs> {
    if let (Some(duplicates), false) = (&duplicates, originals.is_empty()) {
        return Ok(DedupDirs::Complete {
            duplicates: duplicates.clone(),
            originals,
        });
    }
    let Some(asker) = asker else {
        return Ok(DedupDirs::Missing);
    };
    let duplicates = match duplicates {
        Some(dir) => dir,
        None => match asker.ask_dir(DUPLICATES_QUESTION)? {
            DirAnswer::Dir(dir) => dir,
            DirAnswer::Cancelled => return Ok(DedupDirs::Cancelled),
            DirAnswer::Interrupted => return Ok(DedupDirs::Interrupted),
        },
    };
    let originals = if originals.is_empty() {
        match asker.ask_dir(ORIGINALS_QUESTION)? {
            DirAnswer::Dir(dir) => vec![dir],
            DirAnswer::Cancelled => return Ok(DedupDirs::Cancelled),
            DirAnswer::Interrupted => return Ok(DedupDirs::Interrupted),
        }
    } else {
        originals
    };
    Ok(DedupDirs::Complete {
        duplicates,
        originals,
    })
}

/// An answer as a path: surrounding blanks dropped, and a leading `~` or
/// `~/` replaced by `home`, since no shell sees the answer.
pub fn expand_home(answer: &str, home: Option<&Path>) -> PathBuf {
    let answer = answer.trim();
    match (home, answer.strip_prefix("~/")) {
        (Some(home), _) if answer == "~" => home.to_path_buf(),
        (Some(home), Some(rest)) => home.join(rest),
        _ => PathBuf::from(answer),
    }
}

/// Asks on the terminal until the answer is an existing directory. An
/// empty answer or Esc cancels.
pub struct TerminalAsker {
    pub home: Option<PathBuf>,
}

impl AskDir for TerminalAsker {
    fn ask_dir(&mut self, question: &str) -> anyhow::Result<DirAnswer> {
        use inquire::validator::Validation;
        let home = self.home.clone();
        let answer = inquire::Text::new(question)
            .with_help_message("an existing directory; ~ is your home; Esc or empty cancels")
            .with_validator(move |input: &str| {
                if input.trim().is_empty() || expand_home(input, home.as_deref()).is_dir() {
                    Ok(Validation::Valid)
                } else {
                    Ok(Validation::Invalid("not an existing directory".into()))
                }
            })
            .prompt();
        match answer {
            Ok(text) if text.trim().is_empty() => Ok(DirAnswer::Cancelled),
            Ok(text) => Ok(DirAnswer::Dir(expand_home(&text, self.home.as_deref()))),
            Err(inquire::InquireError::OperationCanceled) => Ok(DirAnswer::Cancelled),
            Err(inquire::InquireError::OperationInterrupted) => Ok(DirAnswer::Interrupted),
            Err(err) => Err(err).context("cannot ask for a directory"),
        }
    }
}

#[cfg(test)]
mod tests;
