//! Asking for the directories that were not given as flags (ADR-0008).

use std::path::{Path, PathBuf};

/// One answer to a directory question.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Dir(PathBuf),
    Cancelled,
    Interrupted,
}

pub trait AskDir {
    fn ask_dir(&mut self, question: &str) -> anyhow::Result<Answer>;
}

/// The directories to work on, once complete.
#[derive(Debug, PartialEq, Eq)]
pub enum Dirs {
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
pub fn complete(
    duplicates: Option<PathBuf>,
    originals: Vec<PathBuf>,
    asker: Option<&mut dyn AskDir>,
) -> anyhow::Result<Dirs> {
    if let (Some(duplicates), false) = (&duplicates, originals.is_empty()) {
        return Ok(Dirs::Complete {
            duplicates: duplicates.clone(),
            originals,
        });
    }
    let Some(asker) = asker else {
        return Ok(Dirs::Missing);
    };
    let duplicates = match duplicates {
        Some(dir) => dir,
        None => match asker.ask_dir(DUPLICATES_QUESTION)? {
            Answer::Dir(dir) => dir,
            Answer::Cancelled => return Ok(Dirs::Cancelled),
            Answer::Interrupted => return Ok(Dirs::Interrupted),
        },
    };
    let originals = if originals.is_empty() {
        match asker.ask_dir(ORIGINALS_QUESTION)? {
            Answer::Dir(dir) => vec![dir],
            Answer::Cancelled => return Ok(Dirs::Cancelled),
            Answer::Interrupted => return Ok(Dirs::Interrupted),
        }
    } else {
        originals
    };
    Ok(Dirs::Complete {
        duplicates,
        originals,
    })
}

/// An answer as a path: surrounding blanks dropped, and a leading `~` or
/// `~/` replaced by `home`, since no shell sees the answer.
pub fn expand(answer: &str, home: Option<&Path>) -> PathBuf {
    let answer = answer.trim();
    match (answer.strip_prefix('~'), home) {
        (Some(""), Some(home)) => home.to_path_buf(),
        (Some(rest), Some(home)) if rest.starts_with('/') => home.join(&rest[1..]),
        _ => PathBuf::from(answer),
    }
}

/// Asks on the terminal until the answer is an existing directory. An
/// empty answer or Esc cancels.
pub struct TerminalAsker {
    pub home: Option<PathBuf>,
}

impl AskDir for TerminalAsker {
    fn ask_dir(&mut self, question: &str) -> anyhow::Result<Answer> {
        use inquire::validator::Validation;
        let home = self.home.clone();
        let answer = inquire::Text::new(question)
            .with_help_message("an existing directory; ~ is your home; Esc or empty cancels")
            .with_validator(move |input: &str| {
                if input.trim().is_empty() || expand(input, home.as_deref()).is_dir() {
                    Ok(Validation::Valid)
                } else {
                    Ok(Validation::Invalid("not an existing directory".into()))
                }
            })
            .prompt();
        match answer {
            Ok(text) if text.trim().is_empty() => Ok(Answer::Cancelled),
            Ok(text) => Ok(Answer::Dir(expand(&text, self.home.as_deref()))),
            Err(inquire::InquireError::OperationCanceled) => Ok(Answer::Cancelled),
            Err(inquire::InquireError::OperationInterrupted) => Ok(Answer::Interrupted),
            Err(err) => Err(err.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers from a list and records the questions.
    struct Scripted {
        answers: Vec<Answer>,
        asked: Vec<String>,
    }

    impl Scripted {
        fn new(answers: Vec<Answer>) -> Self {
            Self {
                answers,
                asked: Vec::new(),
            }
        }
    }

    impl AskDir for Scripted {
        fn ask_dir(&mut self, question: &str) -> anyhow::Result<Answer> {
            self.asked.push(question.to_string());
            Ok(self.answers.remove(0))
        }
    }

    fn dir(path: &str) -> Answer {
        Answer::Dir(PathBuf::from(path))
    }

    fn complete_dirs(dups: &str, origs: &[&str]) -> Dirs {
        Dirs::Complete {
            duplicates: PathBuf::from(dups),
            originals: origs.iter().map(PathBuf::from).collect(),
        }
    }

    #[test]
    fn flags_need_no_questions() {
        let mut asker = Scripted::new(vec![]);
        let dirs = complete(
            Some(PathBuf::from("/d")),
            vec![PathBuf::from("/o1"), PathBuf::from("/o2")],
            Some(&mut asker),
        )
        .unwrap();
        assert_eq!(dirs, complete_dirs("/d", &["/o1", "/o2"]));
        assert!(asker.asked.is_empty());
    }

    #[test]
    fn asks_for_both_when_nothing_is_given() {
        let mut asker = Scripted::new(vec![dir("/d"), dir("/o")]);
        let dirs = complete(None, vec![], Some(&mut asker)).unwrap();
        assert_eq!(dirs, complete_dirs("/d", &["/o"]));
        assert_eq!(asker.asked, [DUPLICATES_QUESTION, ORIGINALS_QUESTION]);
    }

    #[test]
    fn asks_only_for_what_is_missing() {
        let mut asker = Scripted::new(vec![dir("/o")]);
        let dirs = complete(Some(PathBuf::from("/d")), vec![], Some(&mut asker)).unwrap();
        assert_eq!(dirs, complete_dirs("/d", &["/o"]));
        assert_eq!(asker.asked, [ORIGINALS_QUESTION]);
        let mut asker = Scripted::new(vec![dir("/d")]);
        let dirs = complete(None, vec![PathBuf::from("/o")], Some(&mut asker)).unwrap();
        assert_eq!(dirs, complete_dirs("/d", &["/o"]));
        assert_eq!(asker.asked, [DUPLICATES_QUESTION]);
    }

    #[test]
    fn cancel_and_interrupt_stop_at_once() {
        let mut asker = Scripted::new(vec![Answer::Cancelled]);
        assert_eq!(
            complete(None, vec![], Some(&mut asker)).unwrap(),
            Dirs::Cancelled
        );
        assert_eq!(asker.asked.len(), 1);
        let mut asker = Scripted::new(vec![dir("/d"), Answer::Interrupted]);
        assert_eq!(
            complete(None, vec![], Some(&mut asker)).unwrap(),
            Dirs::Interrupted
        );
    }

    #[test]
    fn missing_without_an_asker() {
        assert_eq!(complete(None, vec![], None).unwrap(), Dirs::Missing);
        assert_eq!(
            complete(Some(PathBuf::from("/d")), vec![], None).unwrap(),
            Dirs::Missing
        );
        assert_eq!(
            complete(None, vec![PathBuf::from("/o")], None).unwrap(),
            Dirs::Missing
        );
    }

    #[test]
    fn expands_the_home_directory() {
        let home = Some(Path::new("/home/u"));
        assert_eq!(
            expand(" ~/Pictures ", home),
            PathBuf::from("/home/u/Pictures")
        );
        assert_eq!(expand("~", home), PathBuf::from("/home/u"));
        assert_eq!(expand("~other/x", home), PathBuf::from("~other/x"));
        assert_eq!(expand("/abs", home), PathBuf::from("/abs"));
        assert_eq!(expand("rel/dir", home), PathBuf::from("rel/dir"));
        assert_eq!(expand("~/x", None), PathBuf::from("~/x"));
    }
}
