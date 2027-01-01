use super::*;

fn scanned(path: &Path) -> ScannedFile {
    ScannedFile {
        path: path.to_path_buf(),
        size_bytes: 1,
        last_modified: None,
    }
}

#[test]
fn only_content_that_is_all_zeros_counts() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("file");
    let check = |content: &[u8]| {
        fs::write(&path, content).unwrap();
        has_only_zeros(&path).unwrap()
    };
    assert!(check(&[0]));
    assert!(check(&vec![0; CHUNK_SIZE]));
    assert!(check(&vec![0; 3 * CHUNK_SIZE + 1]));
    assert!(!check(b""));
    assert!(!check(b"0"));
    for position in [0, CHUNK_SIZE - 1, CHUNK_SIZE, 3 * CHUNK_SIZE] {
        let mut content = vec![0; 3 * CHUNK_SIZE + 1];
        content[position] = 1;
        assert!(!check(&content), "a byte at {position} was missed");
    }
}

#[test]
fn a_file_with_a_hole_counts_as_zeros() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("sparse");
    File::create(&path).unwrap().set_len(1024 * 1024).unwrap();
    assert!(has_only_zeros(&path).unwrap());
}

#[test]
fn zero_files_are_kept_and_unreadable_ones_reported() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = ["zero", "text", "gone"].map(|name| tmp.path().join(name));
    fs::write(&paths[0], [0; 10]).unwrap();
    fs::write(&paths[1], b"text").unwrap();
    let highest = AtomicUsize::new(0);
    let found = find_zero_files(paths.iter().map(|path| scanned(path)).collect(), &|done| {
        highest.fetch_max(done, Ordering::Relaxed);
    });
    assert_eq!(found.files.len(), 1);
    assert_eq!(found.files[0].path, paths[0]);
    assert_eq!(found.warnings.len(), 1);
    assert_eq!(found.warnings[0].path, paths[2]);
    assert_eq!(highest.into_inner(), 3);
}

#[test]
fn a_zero_file_is_deleted() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("zero");
    fs::write(&path, [0; 10]).unwrap();
    delete_zero_file(&scanned(&path)).unwrap();
    assert!(!path.exists());
    assert!(tmp.path().exists());
}

#[test]
fn a_file_that_got_content_since_the_scan_is_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("file");
    fs::write(&path, [0, 0, 7]).unwrap();
    let err = delete_zero_file(&scanned(&path)).unwrap_err();
    assert!(matches!(err, ZeroError::NotZero(_)), "{err:?}");
    fs::write(&path, b"").unwrap();
    let err = delete_zero_file(&scanned(&path)).unwrap_err();
    assert!(matches!(err, ZeroError::NotZero(_)), "{err:?}");
    assert!(path.exists());
}

#[cfg(unix)]
#[test]
fn a_symlink_put_in_its_place_is_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let real = tmp.path().join("real");
    let link = tmp.path().join("link");
    fs::write(&real, [0; 10]).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let err = delete_zero_file(&scanned(&link)).unwrap_err();
    assert!(matches!(err, ZeroError::NotAFile(_)), "{err:?}");
    assert!(real.exists());
    assert!(link.symlink_metadata().is_ok());
}
