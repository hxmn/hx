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
