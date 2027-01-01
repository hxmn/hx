use super::*;
use std::os::unix::fs::symlink;

struct Tree {
    temp_dir: tempfile::TempDir,
}

impl Tree {
    fn new(files: &[(&str, &str)]) -> Self {
        let temp_dir = tempfile::tempdir().unwrap();
        let tree = Self { temp_dir };
        for (path, content) in files {
            let path = tree.path(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        tree
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.temp_dir.path().join(relative)
    }

    fn plan(&self, action: Action, sources: &[&str], to: &str) -> Result<Plan, PlanError> {
        self.plan_formatted(action, sources, to, None, None)
    }

    fn plan_formatted(
        &self,
        action: Action,
        sources: &[&str],
        to: &str,
        dir: Option<&str>,
        name: Option<&str>,
    ) -> Result<Plan, PlanError> {
        let sources: Vec<PathBuf> = sources.iter().map(|path| self.path(path)).collect();
        let dir_format = dir.map(|text| Format::parse_dir(text).unwrap());
        let name_format = name.map(|text| Format::parse_name(text).unwrap());
        let options = PlanOptions {
            action,
            sources: &sources,
            destination: &self.path(to),
            dir_format: dir_format.as_ref(),
            name_format: name_format.as_ref(),
            hidden: false,
        };
        plan_transfer(&options, &|_| {})
    }

    fn lines(&self, plan: &Plan) -> Vec<String> {
        let shown = |path: PathBuf| {
            let path = path.strip_prefix(self.temp_dir.path()).unwrap();
            path.to_str().unwrap().to_string()
        };
        let items = plan.items.iter();
        items
            .map(|item| {
                let arrow = if item.is_present { "==" } else { "->" };
                let (source, target) = (shown(item.source.clone()), shown(item.target.path()));
                format!("{source} {arrow} {target}")
            })
            .collect()
    }
}

const YEARS: Option<&str> = Some("%YYYY");

#[test]
fn a_file_gets_the_path_or_goes_into_the_directory() {
    let tree = Tree::new(&[("a", "1"), ("dir/x", "2")]);
    let plan = |sources: &[&str], to| {
        let plan = tree.plan(Action::Copy, sources, to)?;
        Ok::<_, PlanError>(tree.lines(&plan))
    };
    assert_eq!(plan(&["a"], "b").unwrap(), ["a -> b"]);
    assert_eq!(plan(&["a"], "dir").unwrap(), ["a -> dir/a"]);
    assert_eq!(
        plan(&["a", "dir/x"], "dir").unwrap(),
        ["a -> dir/a", "dir/x == dir/x"]
    );
    assert!(matches!(
        plan(&["a"], "new/"),
        Err(PlanError::NotDirectory(_))
    ));
    assert!(matches!(
        plan(&["a", "dir/x"], "b"),
        Err(PlanError::NotDirectory(_))
    ));
    assert!(matches!(
        plan(&["a"], "no/b"),
        Err(PlanError::Destination { .. })
    ));
    assert!(matches!(
        plan(&["missing"], "b"),
        Err(PlanError::Source { .. })
    ));
}

#[test]
fn a_directory_is_copied_like_with_cp() {
    let tree = Tree::new(&[("src/sub/.x", "1"), ("dst/y", "2"), ("file", "3")]);
    fs::create_dir(tree.path("src/empty")).unwrap();
    let plan = |source, to| tree.plan(Action::Copy, &[source], to);
    let new = plan("src", "new").unwrap();
    assert_eq!(tree.lines(&new), ["src/sub/.x -> new/sub/.x"]);
    assert_eq!(new.dirs.len(), 3);
    let below = plan("src", "dst").unwrap();
    assert_eq!(tree.lines(&below), ["src/sub/.x -> dst/src/sub/.x"]);
    let content = plan("src/.", "dst").unwrap();
    assert_eq!(tree.lines(&content), ["src/sub/.x -> dst/sub/.x"]);
    assert!(matches!(
        plan("src", "file"),
        Err(PlanError::NotDirectory(_))
    ));
}

#[test]
fn a_directory_never_goes_into_itself() {
    let tree = Tree::new(&[("src/sub/x", "1")]);
    symlink(tree.path("src"), tree.path("link")).unwrap();
    for to in ["src", "src/new", "src/sub", "link/sub", "."] {
        for action in [Action::Copy, Action::Move] {
            let plan = tree.plan(action, &["src"], to);
            assert!(matches!(plan, Err(PlanError::IntoItself { .. })), "{to}");
        }
    }
}

#[test]
fn a_directory_is_moved_whole_when_its_name_is_free() {
    let tree = Tree::new(&[("a/x/1", "1"), ("b/x/1", "2"), ("dst/a/x/1", "3")]);
    let plan = |sources: &[&str], to| tree.lines(&tree.plan(Action::Move, sources, to).unwrap());
    assert_eq!(plan(&["a"], "new"), ["a -> new"]);
    assert_eq!(plan(&["b"], "dst"), ["b -> dst/b"]);
    assert_eq!(plan(&["a"], "dst"), ["a/x/1 -> dst/a/x/1-1"]);
    assert_eq!(
        plan(&["a/x", "b/x"], "dst"),
        ["a/x/1 -> dst/x/1", "b/x/1 -> dst/x/1-1"]
    );
}

#[test]
fn a_symlink_is_followed_only_by_copy() {
    let tree = Tree::new(&[("file", "1")]);
    symlink("file", tree.path("link")).unwrap();
    let kind = |action| tree.plan(action, &["link"], "new").unwrap().items[0].kind;
    assert_eq!(kind(Action::Copy), Kind::File);
    assert_eq!(kind(Action::Move), Kind::Symlink);
}

#[test]
fn a_taken_name_gets_a_counter_and_the_same_content_is_skipped() {
    let tree = Tree::new(&[
        ("src/a/IMG.jpg", "1"),
        ("src/b/IMG.jpg", "2"),
        ("src/c/IMG.jpg", "1"),
        ("src/d/IMG.jpg", "3"),
        ("dst/files/IMG.jpg", "0"),
        ("dst/files/IMG-1.jpg", "3"),
    ]);
    let plan = tree
        .plan_formatted(Action::Move, &["src"], "dst", Some("files"), None)
        .unwrap();
    assert_eq!(
        tree.lines(&plan),
        [
            "src/a/IMG.jpg -> dst/files/IMG-2.jpg",
            "src/b/IMG.jpg -> dst/files/IMG-3.jpg",
            "src/c/IMG.jpg == dst/files/IMG-2.jpg",
            "src/d/IMG.jpg == dst/files/IMG-1.jpg",
        ]
    );
    assert!(plan.items.iter().all(|item| item.date.is_none()));
}

#[test]
fn formats_build_directories_and_names() {
    let tree = Tree::new(&[
        ("src/IMG_20190102_030405.jpg", "1"),
        ("src/sub/2020-06-07.txt", "2"),
        ("src/.hidden", "3"),
    ]);
    symlink("sub", tree.path("src/link")).unwrap();
    let plan = |dir, name| {
        let plan = tree.plan_formatted(Action::Copy, &["src"], "dst", dir, name);
        plan.unwrap()
    };
    let dirs = plan(Some("%YYYY/%YYYY-%MM"), None);
    assert_eq!(
        tree.lines(&dirs),
        [
            "src/IMG_20190102_030405.jpg -> dst/2019/2019-01/IMG_20190102_030405.jpg",
            "src/sub/2020-06-07.txt -> dst/2020/2020-06/2020-06-07.txt",
        ]
    );
    assert_eq!((dirs.hidden, dirs.symlinks), (1, 1));
    assert_eq!(dirs.dirs, []);
    let names = plan(None, Some("%HH%mm"));
    assert_eq!(
        tree.lines(&names),
        [
            "src/IMG_20190102_030405.jpg -> dst/0304.jpg",
            "src/sub/2020-06-07.txt -> dst/sub/0000.txt",
        ]
    );
    let both = plan(YEARS, Some("%name.%ext"));
    assert_eq!(both.items.len(), 2);
}

#[test]
fn sorting_in_place_moves_only_what_is_elsewhere() {
    let tree = Tree::new(&[("p/20190102.jpg", "1"), ("p/2020/20200102.jpg", "2")]);
    let plan = tree.plan_formatted(Action::Move, &["p"], "p", YEARS, None);
    assert_eq!(
        tree.lines(&plan.unwrap()),
        [
            "p/20190102.jpg -> p/2019/20190102.jpg",
            "p/2020/20200102.jpg == p/2020/20200102.jpg",
        ]
    );
}

#[test]
fn a_destination_inside_the_source_is_not_searched() {
    let tree = Tree::new(&[("p/20190102.jpg", "1"), ("p/sorted/2018/old.jpg", "2")]);
    let plan = tree.plan_formatted(Action::Copy, &["p"], "p/sorted", YEARS, None);
    assert_eq!(
        tree.lines(&plan.unwrap()),
        ["p/20190102.jpg -> p/sorted/2019/20190102.jpg"]
    );
}

#[test]
fn a_format_needs_a_directory() {
    let tree = Tree::new(&[("a", "1"), ("b", "2")]);
    let plan = tree.plan_formatted(Action::Copy, &["a"], "b", YEARS, None);
    assert!(matches!(plan, Err(PlanError::NotDirectory(_))));
}
