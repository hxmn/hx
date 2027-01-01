use super::*;
use crate::scan::tests::touch;

fn names(found: &FileScan, root: &Path) -> Vec<String> {
    let root = fs::canonicalize(root).unwrap();
    let mut names: Vec<String> = found
        .files
        .iter()
        .map(|f| f.path.strip_prefix(&root).unwrap().display().to_string())
        .collect();
    names.sort();
    names
}

#[test]
fn every_file_with_content_is_listed() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    touch(&r.join("top"), 0);
    touch(&r.join("p/node_modules/m/index.js"), 0);
    fs::write(r.join("empty"), b"").unwrap();
    fs::write(r.join("p/three"), b"abc").unwrap();
    let found = scan_files(&[r.join("p"), r.to_path_buf()], &ScanOptions::default()).unwrap();
    assert_eq!(
        names(&found, r),
        ["p/node_modules/m/index.js", "p/three", "top"]
    );
    assert_eq!(found.roots, [fs::canonicalize(r).unwrap()]);
    let three = found.files.iter().find(|f| f.path.ends_with("three"));
    assert_eq!(three.unwrap().size_bytes, 3);
    assert!(three.unwrap().last_modified.is_some());
    assert!(found.warnings.is_empty());
}

#[test]
fn hidden_files_need_the_option_and_vcs_directories_never_count() {
    let tmp = tempfile::tempdir().unwrap();
    let r = fs::canonicalize(tmp.path()).unwrap();
    touch(&r.join("seen"), 0);
    touch(&r.join(".file"), 0);
    touch(&r.join(".dir/file"), 0);
    touch(&r.join(".git/objects/x"), 0);
    touch(&r.join("skip/file"), 0);
    let mut options = ScanOptions {
        hidden: false,
        exclude: vec![r.join("skip")],
    };
    let roots = [r.clone()];
    assert_eq!(names(&scan_files(&roots, &options).unwrap(), &r), ["seen"]);
    options.hidden = true;
    assert_eq!(
        names(&scan_files(&roots, &options).unwrap(), &r),
        [".dir/file", ".file", "seen"]
    );
}

#[cfg(unix)]
#[test]
fn symlinks_are_not_followed_or_listed() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    touch(&outside.path().join("secret"), 0);
    let r = tmp.path();
    touch(&r.join("real"), 0);
    std::os::unix::fs::symlink(outside.path(), r.join("dir-link")).unwrap();
    std::os::unix::fs::symlink(r.join("real"), r.join("file-link")).unwrap();
    let found = scan_files(&[r.to_path_buf()], &ScanOptions::default()).unwrap();
    assert_eq!(names(&found, r), ["real"]);
}

#[test]
fn a_missing_root_is_an_error() {
    let tmp = tempfile::tempdir().unwrap();
    let err = scan_files(&[tmp.path().join("missing")], &ScanOptions::default()).unwrap_err();
    assert!(matches!(err, ScanError::InvalidRoot { .. }), "{err:?}");
}
