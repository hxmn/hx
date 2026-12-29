use super::*;
use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Section {
    #[serde(default)]
    name: String,
}

#[test]
fn default_path_prefers_absolute_xdg() {
    assert_eq!(
        default_path(Some(OsStr::new("/x")), Some(OsStr::new("/h"))),
        Some(PathBuf::from("/x/hx/config.toml"))
    );
}

#[test]
fn default_path_ignores_empty_or_relative_xdg() {
    for xdg in ["", "rel"] {
        assert_eq!(
            default_path(Some(OsStr::new(xdg)), Some(OsStr::new("/h"))),
            Some(PathBuf::from("/h/.config/hx/config.toml")),
            "xdg = {xdg:?}"
        );
    }
}

#[test]
fn default_path_without_home_is_none() {
    assert_eq!(default_path(None, None), None);
    assert_eq!(default_path(None, Some(OsStr::new(""))), None);
}

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, text).unwrap();
    path
}

#[test]
fn load_reads_explicit_file() {
    let tmp = tempfile::tempdir().unwrap();
    let path = write(tmp.path(), "c.toml", "name = \"a\"\n");
    let config: Section = load(Some(&path)).unwrap();
    assert_eq!(config.name, "a");
}

#[test]
fn load_explicit_missing_file_is_error() {
    let tmp = tempfile::tempdir().unwrap();
    let err = load::<Section>(Some(&tmp.path().join("none.toml"))).unwrap_err();
    assert!(matches!(err, ConfigError::Read { .. }), "{err:?}");
}

#[test]
fn load_rejects_invalid_toml() {
    let tmp = tempfile::tempdir().unwrap();
    let path = write(tmp.path(), "c.toml", "name = \n");
    let err = load::<Section>(Some(&path)).unwrap_err();
    assert!(matches!(err, ConfigError::Parse { .. }), "{err:?}");
}

#[test]
fn load_rejects_unknown_key() {
    let tmp = tempfile::tempdir().unwrap();
    let path = write(tmp.path(), "c.toml", "nope = 1\n");
    let err = load::<Section>(Some(&path)).unwrap_err();
    assert!(matches!(err, ConfigError::Parse { .. }), "{err:?}");
}
