use super::*;

#[test]
fn xdg_cache_home_wins_when_absolute() {
    assert_eq!(
        cache_dir(Some(OsStr::new("/x/cache")), Some(OsStr::new("/home/u"))),
        Some(PathBuf::from("/x/cache/hx"))
    );
}

#[test]
fn falls_back_to_home() {
    for xdg in [
        None,
        Some(OsStr::new("")),
        Some(OsStr::new("relative/cache")),
    ] {
        assert_eq!(
            cache_dir(xdg, Some(OsStr::new("/home/u"))),
            Some(PathBuf::from("/home/u/.cache/hx"))
        );
    }
}

#[test]
fn there_is_no_cache_dir_without_home() {
    assert_eq!(cache_dir(None, None), None);
    assert_eq!(
        cache_dir(Some(OsStr::new("rel")), Some(OsStr::new(""))),
        None
    );
}
