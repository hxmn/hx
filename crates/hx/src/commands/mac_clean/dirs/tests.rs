use super::*;

fn paths(items: &[&str]) -> Vec<PathBuf> {
    items.iter().map(PathBuf::from).collect()
}

#[test]
fn macos_defaults_come_from_the_environment() {
    let extra = paths(&["/Volumes/Data/Applications"]);
    let dirs = resolve_dirs(DirInputs {
        is_macos: true,
        home: None,
        app_dirs: &[],
        env_home: Some(PathBuf::from("/Users/u")),
        config_app_dirs: &extra,
    })
    .unwrap();
    assert_eq!(dirs.home, PathBuf::from("/Users/u"));
    assert_eq!(
        dirs.app_dirs,
        paths(&[
            "/Applications",
            "/Users/u/Applications",
            "/Volumes/Data/Applications"
        ])
    );
}

#[test]
fn apps_flag_replaces_every_other_app_directory() {
    let given = paths(&["/a", "/b"]);
    let extra = paths(&["/Volumes/Data/Applications"]);
    for is_macos in [true, false] {
        let dirs = resolve_dirs(DirInputs {
            is_macos,
            home: Some(Path::new("/mnt/mac/Users/u")),
            app_dirs: &given,
            env_home: Some(PathBuf::from("/home/me")),
            config_app_dirs: &extra,
        })
        .unwrap();
        assert_eq!(dirs.home, PathBuf::from("/mnt/mac/Users/u"));
        assert_eq!(dirs.app_dirs, given);
    }
}

#[test]
fn other_systems_need_the_home_flag() {
    let given = paths(&["/a"]);
    for apps in [&[][..], &given[..]] {
        let err = resolve_dirs(DirInputs {
            is_macos: false,
            home: None,
            app_dirs: apps,
            env_home: Some(PathBuf::from("/home/me")),
            config_app_dirs: &[],
        })
        .unwrap_err();
        assert!(err.contains("pass --home <DIR> and --apps <DIR>"), "{err}");
    }
}

#[test]
fn macos_without_home_variable_is_an_error() {
    for env_home in [None, Some(PathBuf::new())] {
        let err = resolve_dirs(DirInputs {
            is_macos: true,
            home: None,
            app_dirs: &[],
            env_home,
            config_app_dirs: &[],
        })
        .unwrap_err();
        assert!(err.starts_with("HOME is not set"), "{err}");
    }
}
