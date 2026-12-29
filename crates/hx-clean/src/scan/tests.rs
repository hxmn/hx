use super::*;
use crate::rules::Rule;
use std::time::Duration;

fn rule(name: &str, dirs: &[&str], markers: &[&str], inner: &[&str]) -> Rule {
    let v = |x: &[&str]| x.iter().map(ToString::to_string).collect();
    Rule {
        name: name.into(),
        dirs: v(dirs),
        markers: v(markers),
        inner_markers: v(inner),
    }
}

fn rules() -> RuleSet {
    RuleSet::new(vec![
        rule("rust", &["target"], &["Cargo.toml"], &[]),
        rule("node", &["node_modules"], &["package.json"], &[]),
        rule("python-venv", &[".venv", "venv"], &[], &["pyvenv.cfg"]),
        rule("dotnet", &["bin", "obj"], &["*.csproj"], &[]),
    ])
    .unwrap()
}

/// Creates the file (and its parents) and sets its modification time to
/// `age_days` ago.
pub(crate) fn touch(path: &Path, age_days: u64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"x").unwrap();
    let time = SystemTime::now() - Duration::from_secs(age_days * 86_400);
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(time)
        .unwrap();
}

fn names(found: &Scan, root: &Path) -> Vec<String> {
    let root = fs::canonicalize(root).unwrap();
    let mut names: Vec<String> = found
        .artifacts
        .iter()
        .map(|a| a.path.strip_prefix(&root).unwrap().display().to_string())
        .collect();
    names.sort();
    names
}

fn age_days(time: SystemTime) -> u64 {
    SystemTime::now().duration_since(time).unwrap().as_secs() / 86_400
}

#[test]
fn only_directories_with_a_marker_are_found() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    touch(&r.join("a/Cargo.toml"), 0);
    touch(&r.join("a/target/debug/x"), 0);
    touch(&r.join("nomarker/target/x"), 0);
    touch(&r.join("web/package.json"), 0);
    touch(&r.join("web/node_modules/m/package.json"), 0);
    touch(&r.join("web/node_modules/m/node_modules/n/index.js"), 0);
    touch(&r.join("py/.venv/pyvenv.cfg"), 0);
    touch(&r.join("cs/app.csproj"), 0);
    touch(&r.join("cs/bin/x.dll"), 0);
    touch(&r.join("cs/obj/x.o"), 0);
    touch(&r.join(".hidden/p/Cargo.toml"), 0);
    touch(&r.join(".hidden/p/target/x"), 0);
    touch(&r.join("lib/node_modules/npm/package.json"), 0);
    touch(&r.join("lib/node_modules/npm/node_modules/x/i.js"), 0);

    let found = scan(&[r.to_path_buf()], &rules(), &ScanOptions::default()).unwrap();
    assert_eq!(
        names(&found, r),
        [
            "a/target",
            "cs/bin",
            "cs/obj",
            "py/.venv",
            "web/node_modules"
        ]
    );

    let opts = ScanOptions {
        hidden: true,
        ..Default::default()
    };
    let found = scan(&[r.to_path_buf()], &rules(), &opts).unwrap();
    assert!(names(&found, r).contains(&".hidden/p/target".to_string()));
}

#[test]
fn last_modified_ignores_artifacts_and_vcs() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    touch(&r.join("p/Cargo.toml"), 400);
    touch(&r.join("p/src/deep/main.rs"), 100);
    touch(&r.join("p/target/fresh.o"), 0);
    touch(&r.join("p/.git/index"), 0);

    let found = scan(&[r.to_path_buf()], &rules(), &ScanOptions::default()).unwrap();
    assert_eq!(found.artifacts.len(), 1);
    let days = age_days(found.artifacts[0].last_modified.unwrap());
    assert!((99..=101).contains(&days), "days = {days}");
}

#[test]
fn nested_roots_and_symlinks_add_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    touch(&r.join("p/Cargo.toml"), 0);
    touch(&r.join("p/target/x"), 0);
    touch(&r.join("q/Cargo.toml"), 0);
    #[cfg(unix)]
    std::os::unix::fs::symlink(r.join("p/target"), r.join("q/target")).unwrap();

    let roots = [r.to_path_buf(), r.join("p")];
    let found = scan(&roots, &rules(), &ScanOptions::default()).unwrap();
    assert_eq!(names(&found, r), ["p/target"]);
    assert_eq!(found.roots, [fs::canonicalize(r).unwrap()]);
}

#[test]
fn excluded_paths_are_not_entered() {
    let tmp = tempfile::tempdir().unwrap();
    let r = fs::canonicalize(tmp.path()).unwrap();
    touch(&r.join("skip/p/Cargo.toml"), 0);
    touch(&r.join("skip/p/target/x"), 0);

    let opts = ScanOptions {
        hidden: false,
        exclude: vec![r.join("skip")],
    };
    let found = scan(std::slice::from_ref(&r), &rules(), &opts).unwrap();
    assert!(found.artifacts.is_empty());
}

#[test]
fn missing_root_is_error() {
    let tmp = tempfile::tempdir().unwrap();
    let missing = tmp.path().join("missing");
    let err = scan(&[missing], &rules(), &ScanOptions::default()).unwrap_err();
    assert!(matches!(err, ScanError::InvalidRoot { .. }), "{err:?}");
    assert!(err.to_string().starts_with("cannot scan "), "{err}");
}

#[test]
fn file_root_is_error() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("file");
    fs::write(&file, b"x").unwrap();
    let err = scan(&[file], &rules(), &ScanOptions::default()).unwrap_err();
    assert!(matches!(err, ScanError::NotADirectory { .. }), "{err:?}");
    assert!(err.to_string().ends_with("not a directory"), "{err}");
}

#[test]
fn project_without_files_has_unknown_time() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    touch(&r.join("py/.venv/pyvenv.cfg"), 0);
    let found = scan(&[r.to_path_buf()], &rules(), &ScanOptions::default()).unwrap();
    assert_eq!(found.artifacts.len(), 1);
    assert_eq!(found.artifacts[0].last_modified, None);
}

#[test]
fn a_nested_project_counts_for_the_outer_one() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    touch(&r.join("outer/Cargo.toml"), 400);
    touch(&r.join("outer/target/x"), 0);
    touch(&r.join("outer/inner/package.json"), 10);
    touch(&r.join("outer/inner/node_modules/m.js"), 0);

    let found = scan(&[r.to_path_buf()], &rules(), &ScanOptions::default()).unwrap();
    assert_eq!(found.artifacts.len(), 2);
    for artifact in &found.artifacts {
        let days = age_days(artifact.last_modified.unwrap());
        assert!((9..=11).contains(&days), "{artifact:?}: days = {days}");
    }
}
