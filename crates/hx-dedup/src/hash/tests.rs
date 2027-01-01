use super::*;
use std::fs;

#[test]
fn equal_content_has_an_equal_hash() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, b, c) = (
        tmp.path().join("a"),
        tmp.path().join("b"),
        tmp.path().join("c"),
    );
    fs::write(&a, b"hello").unwrap();
    fs::write(&b, b"hello").unwrap();
    fs::write(&c, b"hellO").unwrap();
    assert_eq!(hash_file(&a).unwrap(), hash_file(&b).unwrap());
    assert_ne!(hash_file(&a).unwrap(), hash_file(&c).unwrap());
    assert_eq!(hash_file(&a).unwrap(), blake3::hash(b"hello"));
}

#[test]
fn hash_of_missing_file_is_an_error() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(hash_file(&tmp.path().join("missing")).is_err());
}
