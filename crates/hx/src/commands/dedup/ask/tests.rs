use super::*;

struct Scripted {
    answers: Vec<DirAnswer>,
    asked: Vec<String>,
}

impl Scripted {
    fn new(answers: Vec<DirAnswer>) -> Self {
        Self {
            answers,
            asked: Vec::new(),
        }
    }
}

impl AskDir for Scripted {
    fn ask_dir(&mut self, question: &str) -> anyhow::Result<DirAnswer> {
        self.asked.push(question.to_string());
        Ok(self.answers.remove(0))
    }
}

fn dir(path: &str) -> DirAnswer {
    DirAnswer::Dir(PathBuf::from(path))
}

fn complete_dirs(duplicates: &str, originals: &[&str]) -> DedupDirs {
    DedupDirs::Complete(Dirs::Separate {
        duplicates: PathBuf::from(duplicates),
        originals: originals.iter().map(PathBuf::from).collect(),
    })
}

#[test]
fn flags_need_no_questions() {
    let mut asker = Scripted::new(vec![]);
    let dirs = ask_missing_dirs(
        Some(PathBuf::from("/d")),
        vec![PathBuf::from("/o1"), PathBuf::from("/o2")],
        Some(&mut asker),
    )
    .unwrap();
    assert_eq!(dirs, complete_dirs("/d", &["/o1", "/o2"]));
    assert_eq!(asker.asked, Vec::<String>::new());
}

#[test]
fn asks_for_both_when_nothing_is_given() {
    let mut asker = Scripted::new(vec![dir("/d"), dir("/o")]);
    let dirs = ask_missing_dirs(None, vec![], Some(&mut asker)).unwrap();
    assert_eq!(dirs, complete_dirs("/d", &["/o"]));
    assert_eq!(asker.asked, [DUPLICATES_QUESTION, ORIGINALS_QUESTION]);
}

#[test]
fn asks_only_for_what_is_missing() {
    let mut asker = Scripted::new(vec![dir("/o")]);
    let dirs = ask_missing_dirs(Some(PathBuf::from("/d")), vec![], Some(&mut asker)).unwrap();
    assert_eq!(dirs, complete_dirs("/d", &["/o"]));
    assert_eq!(asker.asked, [ORIGINALS_QUESTION]);
    let mut asker = Scripted::new(vec![dir("/d")]);
    let dirs = ask_missing_dirs(None, vec![PathBuf::from("/o")], Some(&mut asker)).unwrap();
    assert_eq!(dirs, complete_dirs("/d", &["/o"]));
    assert_eq!(asker.asked, [DUPLICATES_QUESTION]);
}

#[test]
fn cancel_and_interrupt_stop_at_once() {
    let mut asker = Scripted::new(vec![DirAnswer::Cancelled]);
    assert_eq!(
        ask_missing_dirs(None, vec![], Some(&mut asker)).unwrap(),
        DedupDirs::Cancelled
    );
    assert_eq!(asker.asked.len(), 1);
    let mut asker = Scripted::new(vec![dir("/d"), DirAnswer::Interrupted]);
    assert_eq!(
        ask_missing_dirs(None, vec![], Some(&mut asker)).unwrap(),
        DedupDirs::Interrupted
    );
}

#[test]
fn dirs_stay_missing_without_an_asker() {
    assert_eq!(
        ask_missing_dirs(None, vec![], None).unwrap(),
        DedupDirs::Missing
    );
    assert_eq!(
        ask_missing_dirs(Some(PathBuf::from("/d")), vec![], None).unwrap(),
        DedupDirs::Missing
    );
    assert_eq!(
        ask_missing_dirs(None, vec![PathBuf::from("/o")], None).unwrap(),
        DedupDirs::Missing
    );
}

#[test]
fn expands_the_home_directory() {
    let home = Some(Path::new("/home/u"));
    assert_eq!(
        expand_home(" ~/Pictures ", home),
        PathBuf::from("/home/u/Pictures")
    );
    assert_eq!(expand_home("~", home), PathBuf::from("/home/u"));
    assert_eq!(expand_home("~other/x", home), PathBuf::from("~other/x"));
    assert_eq!(expand_home("/abs", home), PathBuf::from("/abs"));
    assert_eq!(expand_home("rel/dir", home), PathBuf::from("rel/dir"));
    assert_eq!(expand_home("~/x", None), PathBuf::from("~/x"));
}
