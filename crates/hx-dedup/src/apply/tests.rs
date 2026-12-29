use super::*;

struct Trees {
    _temp_dir: tempfile::TempDir,
    duplicates: PathBuf,
    originals: PathBuf,
}

fn trees() -> Trees {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let (duplicates, originals) = (root.join("duplicates"), root.join("originals"));
    fs::create_dir(&duplicates).unwrap();
    fs::create_dir(&originals).unwrap();
    Trees {
        _temp_dir: tmp,
        duplicates,
        originals,
    }
}

fn pair(trees: &Trees, duplicate: &str, text: &str) -> Match {
    let duplicate = trees.duplicates.join(duplicate);
    fs::create_dir_all(duplicate.parent().unwrap()).unwrap();
    fs::write(&duplicate, text).unwrap();
    let original = trees.originals.join("original");
    fs::write(&original, text).unwrap();
    Match {
        duplicate,
        original,
        size_bytes: text.len() as u64,
    }
}

#[test]
fn delete_removes_the_duplicate_only() {
    let t = trees();
    let m = pair(&t, "a", "same");
    apply(Mode::Delete, &t.duplicates, &m).unwrap();
    assert!(!m.duplicate.exists());
    assert_eq!(fs::read_to_string(&m.original).unwrap(), "same");
}

#[cfg(unix)]
#[test]
fn symlink_points_at_the_original() {
    let t = trees();
    let m = pair(&t, "sub/a", "same");
    apply(Mode::Symlink, &t.duplicates, &m).unwrap();
    let meta = fs::symlink_metadata(&m.duplicate).unwrap();
    assert!(meta.file_type().is_symlink());
    assert_eq!(fs::read_link(&m.duplicate).unwrap(), m.original);
    assert_eq!(fs::read_to_string(&m.duplicate).unwrap(), "same");
    assert_eq!(fs::read_dir(t.duplicates.join("sub")).unwrap().count(), 1);
}

#[test]
fn hardlink_shares_the_inode() {
    let t = trees();
    let m = pair(&t, "a", "same");
    apply(Mode::Hardlink, &t.duplicates, &m).unwrap();
    let duplicate = device_and_inode(&fs::metadata(&m.duplicate).unwrap());
    let original = device_and_inode(&fs::metadata(&m.original).unwrap());
    assert_eq!(duplicate, original);
    assert!(matches!(
        apply(Mode::Delete, &t.duplicates, &m),
        Err(ApplyError::SameFile)
    ));
    assert!(m.duplicate.exists());
}

#[test]
fn changed_content_is_refused_in_every_mode() {
    for mode in Mode::ALL {
        let t = trees();
        let m = pair(&t, "a", "same");
        fs::write(&m.duplicate, "diff").unwrap();
        assert!(
            matches!(apply(mode, &t.duplicates, &m), Err(ApplyError::Changed(path)) if path == m.original)
        );
        assert_eq!(fs::read_to_string(&m.duplicate).unwrap(), "diff");
    }
}

#[test]
fn paths_outside_the_root_are_refused() {
    let t = trees();
    let mut m = pair(&t, "a", "same");
    assert!(matches!(
        apply(Mode::Delete, &t.originals, &m),
        Err(ApplyError::OutsideRoot)
    ));
    m.duplicate = t.duplicates.clone();
    assert!(matches!(
        apply(Mode::Delete, &t.duplicates, &m),
        Err(ApplyError::OutsideRoot)
    ));
}

#[test]
fn missing_files_are_errors() {
    let t = trees();
    let m = pair(&t, "a", "same");
    fs::remove_file(&m.original).unwrap();
    assert!(matches!(
        apply(Mode::Delete, &t.duplicates, &m),
        Err(ApplyError::Original { path, .. }) if path == m.original
    ));
    assert!(m.duplicate.exists());
    fs::remove_file(&m.duplicate).unwrap();
    assert!(matches!(
        apply(Mode::Delete, &t.duplicates, &m),
        Err(ApplyError::Io(_))
    ));
}

#[cfg(unix)]
#[test]
fn symlinks_are_never_acted_on() {
    let t = trees();
    let m = pair(&t, "a", "same");
    let target = t.duplicates.join("target");
    fs::write(&target, "same").unwrap();
    fs::remove_file(&m.duplicate).unwrap();
    std::os::unix::fs::symlink(&target, &m.duplicate).unwrap();
    assert!(matches!(
        apply(Mode::Delete, &t.duplicates, &m),
        Err(ApplyError::NotAFile)
    ));
    fs::remove_file(&m.original).unwrap();
    std::os::unix::fs::symlink(&target, &m.original).unwrap();
    fs::remove_file(&m.duplicate).unwrap();
    fs::write(&m.duplicate, "same").unwrap();
    assert!(matches!(
        apply(Mode::Delete, &t.duplicates, &m),
        Err(ApplyError::OriginalNotAFile(path)) if path == m.original
    ));
    assert!(target.exists());
}

#[test]
fn a_leftover_temporary_name_blocks_the_replacement() {
    let t = trees();
    let m = pair(&t, "a", "same");
    fs::write(t.duplicates.join(".a.hx-dedup-tmp"), "someone's").unwrap();
    let err = apply(Mode::Hardlink, &t.duplicates, &m).unwrap_err();
    assert!(matches!(err, ApplyError::Link(_)), "{err:?}");
    assert_eq!(fs::read_to_string(&m.duplicate).unwrap(), "same");
    assert_eq!(
        fs::read_to_string(t.duplicates.join(".a.hx-dedup-tmp")).unwrap(),
        "someone's"
    );
}

#[test]
fn temporary_name_is_hidden_and_next_to_the_file() {
    assert_eq!(
        temporary_path(Path::new("/d/sub/IMG 1.jpg")),
        Some(PathBuf::from("/d/sub/.IMG 1.jpg.hx-dedup-tmp"))
    );
}

#[test]
fn emptied_directories_are_removed_up_to_the_root() {
    let t = trees();
    let root = &t.duplicates;
    for dir in ["a/b/c", "keep/full", "was-empty", "a/also-empty"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    fs::write(root.join("keep/full/x"), "x").unwrap();
    fs::write(root.join("keep/y"), "y").unwrap();
    let deleted = [
        root.join("a/b/c/f1"),
        root.join("keep/f2"),
        root.join("top"),
    ];
    assert_eq!(remove_emptied_dirs(root, &deleted), 2);
    assert!(!root.join("a/b").exists());
    assert!(root.join("a/also-empty").is_dir());
    assert!(root.join("was-empty").is_dir());
    assert!(root.join("keep/full/x").exists());
    assert!(root.is_dir());
}
