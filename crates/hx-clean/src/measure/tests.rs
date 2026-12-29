use super::*;
use std::path::PathBuf;

#[test]
fn a_missing_directory_has_no_size_and_a_full_one_does() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    fs::create_dir_all(r.join("big")).unwrap();
    fs::write(r.join("big/f"), vec![7u8; 1 << 20]).unwrap();
    fs::create_dir_all(r.join("small")).unwrap();
    fs::write(r.join("small/f"), b"x").unwrap();
    assert!(measure_dir(&r.join("big")) >= 1 << 20);
    assert!(measure_dir(&r.join("big")) > measure_dir(&r.join("small")));
    assert_eq!(measure_dir(&r.join("missing")), 0);
}

#[cfg(unix)]
#[test]
fn symlink_targets_are_not_counted() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    fs::write(r.join("big"), vec![7u8; 1 << 20]).unwrap();
    fs::create_dir_all(r.join("links")).unwrap();
    std::os::unix::fs::symlink(r.join("big"), r.join("links/big")).unwrap();
    assert!(measure_dir(&r.join("links")) < 1 << 20);
}

#[test]
fn measure_fills_sizes() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    let mut artifacts: Vec<Artifact> = ["a", "b"]
        .iter()
        .map(|name| {
            let path = r.join(name);
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join("f"), vec![1u8; 64 * 1024]).unwrap();
            Artifact {
                path,
                dir_name: name.to_string(),
                rule: "test".into(),
                project: PathBuf::from(r),
                last_modified: None,
                size_bytes: 0,
            }
        })
        .collect();
    measure(&mut artifacts);
    for artifact in &artifacts {
        assert!(artifact.size_bytes >= 64 * 1024, "{artifact:?}");
    }
}
