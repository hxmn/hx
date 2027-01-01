use super::*;
use crate::format::Format;
use crate::plan::{PlanOptions, plan_transfer};
use std::time::{Duration, SystemTime};

struct Tree {
    temp_dir: tempfile::TempDir,
}

impl Tree {
    fn new(files: &[&str]) -> Self {
        let temp_dir = tempfile::tempdir().unwrap();
        let tree = Self { temp_dir };
        for file in files {
            let path = tree.path(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, file).unwrap();
        }
        tree
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.temp_dir.path().join(relative)
    }

    fn run(&self, action: Action, source: &str, to: &str, dir: Option<&str>) -> (Plan, Carried) {
        let dir_format = dir.map(|text| Format::parse_dir(text).unwrap());
        let options = PlanOptions {
            action,
            sources: &[self.path(source)],
            destination: &self.path(to),
            dir_format: dir_format.as_ref(),
            name_format: None,
            hidden: false,
        };
        let plan = plan_transfer(&options, &|_| {}).unwrap();
        let carried = carry_out(&plan, action, &|_| {});
        (plan, carried)
    }

    fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.path(relative)).unwrap()
    }
}

fn old() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000)
}

fn make_old(path: &Path, mode: u32) {
    let file = File::open(path).unwrap();
    file.set_modified(old()).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn assert_old(path: &Path, mode: u32) {
    let metadata = fs::metadata(path).unwrap();
    assert_eq!(metadata.modified().unwrap(), old());
    assert_eq!(metadata.permissions().mode() & 0o777, mode);
}

#[test]
fn a_copy_has_the_content_times_and_permissions() {
    let tree = Tree::new(&["src/a", "src/sub/b"]);
    fs::create_dir(tree.path("src/empty")).unwrap();
    symlink("sub/b", tree.path("src/link")).unwrap();
    make_old(&tree.path("src/a"), 0o440);
    make_old(&tree.path("src/sub"), 0o550);
    let (_, carried) = tree.run(Action::Copy, "src", "dst", None);
    assert_eq!(carried.warnings, []);
    assert_eq!(tree.read("dst/sub/b"), "src/sub/b");
    assert_old(&tree.path("dst/a"), 0o440);
    assert_old(&tree.path("dst/sub"), 0o550);
    assert!(tree.path("dst/empty").is_dir());
    let link = fs::read_link(tree.path("dst/link")).unwrap();
    assert_eq!(link, Path::new("sub/b"));
    assert_eq!(tree.read("src/a"), "src/a");
    assert_eq!(fs::read_dir(tree.path("dst")).unwrap().count(), 4);
    for dir in ["src/sub", "dst/sub"] {
        fs::set_permissions(tree.path(dir), fs::Permissions::from_mode(0o700)).unwrap();
    }
}

#[test]
fn moving_into_an_existing_directory_merges() {
    let tree = Tree::new(&["src/a", "src/sub/b", "dst/src/a"]);
    fs::create_dir(tree.path("src/empty")).unwrap();
    let (_, carried) = tree.run(Action::Move, "src", "dst", None);
    assert!(matches!(&carried.outcomes[0], Outcome::Done(path) if path.ends_with("src/a-1")));
    assert!(!tree.path("src").exists());
    assert_eq!(tree.read("dst/src/a"), "dst/src/a");
    assert_eq!(tree.read("dst/src/a-1"), "src/a");
    assert_eq!(tree.read("dst/src/sub/b"), "src/sub/b");
    assert!(tree.path("dst/src/empty").is_dir());
}

#[test]
fn a_skipped_file_stays_at_its_source() {
    let tree = Tree::new(&["src/sub/20190102.txt"]);
    fs::create_dir_all(tree.path("dst/2019")).unwrap();
    fs::write(tree.path("dst/2019/20190102.txt"), "src/sub/20190102.txt").unwrap();
    let (_, carried) = tree.run(Action::Move, "src", "dst", Some("%YYYY"));
    assert!(matches!(carried.outcomes[..], [Outcome::Skipped]));
    assert!(tree.path("src/sub/20190102.txt").exists());
}

#[test]
fn sorting_removes_emptied_directories_but_not_the_source() {
    let tree = Tree::new(&["src/a/b/20190102.txt"]);
    fs::create_dir(tree.path("src/was-empty")).unwrap();
    tree.run(Action::Move, "src", "dst", Some("%YYYY/%MM"));
    assert_eq!(
        tree.read("dst/2019/01/20190102.txt"),
        "src/a/b/20190102.txt"
    );
    assert!(!tree.path("src/a").exists());
    assert!(tree.path("src/was-empty").is_dir());
}

#[test]
fn a_directory_moves_file_by_file_between_file_systems() {
    let tree = Tree::new(&["src/a", "src/sub/b"]);
    make_old(&tree.path("src/sub/b"), 0o600);
    symlink("a", tree.path("src/link")).unwrap();
    move_files(&tree.path("src"), &tree.path("dst")).unwrap();
    assert!(!tree.path("src").exists());
    assert_old(&tree.path("dst/sub/b"), 0o600);
    assert!(tree.path("dst/link").is_symlink());
}

#[test]
fn a_directory_that_cannot_be_created_stays_at_its_source() {
    let tree = Tree::new(&["src/a", "dst/src/a", "dst/src/empty"]);
    fs::create_dir(tree.path("src/empty")).unwrap();
    let (_, carried) = tree.run(Action::Move, "src", "dst", None);
    assert_eq!(carried.warnings.len(), 1);
    assert!(tree.path("src/empty").is_dir());
    assert_eq!(tree.read("dst/src/empty"), "dst/src/empty");
}

#[test]
fn a_failure_does_not_stop_the_others() {
    let tree = Tree::new(&["src/a", "src/b", "src/c"]);
    let options = PlanOptions {
        action: Action::Copy,
        sources: &[tree.path("src")],
        destination: &tree.path("dst"),
        dir_format: None,
        name_format: None,
        hidden: false,
    };
    let plan = plan_transfer(&options, &|_| {}).unwrap();
    fs::remove_file(tree.path("src/b")).unwrap();
    let carried = carry_out(&plan, Action::Copy, &|_| {});
    assert!(matches!(
        carried.outcomes[..],
        [Outcome::Done(_), Outcome::Failed(_), Outcome::Done(_)]
    ));
    assert_eq!(fs::read_dir(tree.path("dst")).unwrap().count(), 2);
}
