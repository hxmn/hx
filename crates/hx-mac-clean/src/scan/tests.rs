use super::*;
use crate::survey::tests::{DAY, age_tree, write};
use tempfile::TempDir;

const MIB: usize = 1 << 20;

fn options<'a>(kinds: &'a [ItemKind], ignore: &'a [String]) -> ScanOptions<'a> {
    ScanOptions {
        kinds,
        min_age: 30 * DAY,
        min_size: MIB as u64,
        now: SystemTime::now(),
        ignore,
    }
}

fn scan_all(home: &Path, apps: &InstalledApps) -> Scan {
    scan(home, apps, &options(&ItemKind::ALL, &[]))
}

fn found(home: &Path, scan: &Scan) -> Vec<(String, ItemKind)> {
    let mut found: Vec<(String, ItemKind)> = scan
        .items
        .iter()
        .map(|item| {
            let relative = item.path.strip_prefix(home).unwrap();
            (relative.to_string_lossy().into_owned(), item.kind)
        })
        .collect();
    found.sort();
    found
}

fn installed() -> InstalledApps {
    InstalledApps::from_ids(["com.kept.player"])
}

fn home() -> TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let lib = tmp.path().join("Library");
    write(&lib.join("Preferences/com.gone.editor.plist"), 100);
    write(&lib.join("Preferences/com.kept.player.plist"), 100);
    write(&lib.join("Preferences/com.apple.finder.plist"), 100);
    write(&lib.join("Preferences/loginwindow.plist"), 100);
    write(
        &lib.join("Saved Application State/com.gone.editor.savedState/windows.plist"),
        100,
    );
    write(
        &lib.join("Application Support/com.gone.editor/data.db"),
        100,
    );
    write(
        &lib.join("Application Support/com.kept.player/library.db"),
        100,
    );
    write(
        &lib.join("Application Support/io.tool.cli/config.toml"),
        100,
    );
    write(&lib.join("Application Support/Plain Name/data"), 100);
    write(&lib.join("Caches/com.gone.editor/blob"), 2 * MIB);
    write(&lib.join("Caches/com.kept.player/blob"), 2 * MIB);
    write(&lib.join("Caches/io.tool.cli/blob"), 2 * MIB);
    write(&lib.join("Caches/com.apple.Safari/blob"), 2 * MIB);
    write(&lib.join("Caches/Homebrew/bottle.tar.gz"), 2 * MIB);
    write(&lib.join("Caches/tiny/blob"), 100);
    write(&lib.join("Logs/OldApp/app.log"), 2 * MIB);
    write(
        &lib.join("Developer/Xcode/DerivedData/Proj-abc/build.o"),
        2 * MIB,
    );
    write(&tmp.path().join("Downloads/Editor-1.0.dmg"), 2 * MIB);
    write(&tmp.path().join("Downloads/notes.txt"), 2 * MIB);
    age_tree(tmp.path(), 400);
    tmp
}

#[test]
fn finds_leftovers_and_stale_items() {
    let tmp = home();
    let result = scan_all(tmp.path(), &installed());
    assert_eq!(
        found(tmp.path(), &result),
        [
            ("Downloads/Editor-1.0.dmg".to_string(), ItemKind::Installer),
            (
                "Library/Application Support/com.gone.editor".to_string(),
                ItemKind::Leftover
            ),
            ("Library/Caches/Homebrew".to_string(), ItemKind::Cache),
            (
                "Library/Caches/com.gone.editor".to_string(),
                ItemKind::Leftover
            ),
            (
                "Library/Caches/com.kept.player".to_string(),
                ItemKind::Cache
            ),
            ("Library/Caches/io.tool.cli".to_string(), ItemKind::Cache),
            (
                "Library/Developer/Xcode/DerivedData/Proj-abc".to_string(),
                ItemKind::Xcode
            ),
            ("Library/Logs/OldApp".to_string(), ItemKind::Log),
            (
                "Library/Preferences/com.gone.editor.plist".to_string(),
                ItemKind::Leftover
            ),
            (
                "Library/Saved Application State/com.gone.editor.savedState".to_string(),
                ItemKind::Leftover
            ),
        ]
    );
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    assert_eq!(result.fresh_leftovers, 0);
    assert!(result.leftovers_searched);
}

#[test]
fn leftovers_carry_the_identifier_and_stale_items_do_not() {
    let tmp = home();
    let result = scan_all(tmp.path(), &installed());
    for item in &result.items {
        match item.kind {
            ItemKind::Leftover => {
                assert_eq!(item.bundle_id.as_deref(), Some("com.gone.editor"));
            }
            _ => assert_eq!(item.bundle_id, None, "{item:?}"),
        }
        assert!(item.last_modified.is_some(), "{item:?}");
    }
}

#[test]
fn items_are_sorted_largest_first() {
    let tmp = home();
    let result = scan_all(tmp.path(), &installed());
    let sizes: Vec<u64> = result.items.iter().map(|item| item.size_bytes).collect();
    let mut sorted = sizes.clone();
    sorted.sort_by(|a, b| b.cmp(a));
    assert_eq!(sizes, sorted);
    assert!(sizes.last().unwrap() < &(MIB as u64));
}

#[test]
fn an_installed_vendor_keeps_all_its_identifiers() {
    let tmp = home();
    let lib = tmp.path().join("Library");
    write(&lib.join("Preferences/com.kept.updater.plist"), 100);
    write(&lib.join("Application Support/com.kept.updater/state"), 100);
    age_tree(&lib.join("Preferences/com.kept.updater.plist"), 400);
    age_tree(&lib.join("Application Support/com.kept.updater"), 400);
    let result = scan_all(tmp.path(), &installed());
    assert!(
        !found(tmp.path(), &result)
            .iter()
            .any(|(path, _)| path.contains("com.kept.updater")),
        "{:?}",
        result.items
    );
}

#[test]
fn an_identifier_without_proof_is_not_a_leftover() {
    let tmp = home();
    let result = scan_all(tmp.path(), &installed());
    let paths = found(tmp.path(), &result);
    assert!(
        !paths
            .iter()
            .any(|(p, _)| p.contains("Application Support/io.tool.cli"))
    );
    assert!(paths.contains(&("Library/Caches/io.tool.cli".to_string(), ItemKind::Cache)));
}

#[test]
fn a_recent_change_holds_back_the_whole_vendor() {
    let tmp = home();
    let lib = tmp.path().join("Library");
    write(&lib.join("Caches/com.gone.helper/blob"), 2 * MIB);
    age_tree(&lib.join("Caches/com.gone.helper"), 1);
    let result = scan_all(tmp.path(), &installed());
    let paths = found(tmp.path(), &result);
    assert!(
        !paths.iter().any(|(_, kind)| *kind == ItemKind::Leftover),
        "{paths:?}"
    );
    assert_eq!(result.fresh_leftovers, 4);
    assert!(paths.contains(&("Library/Caches/Homebrew".to_string(), ItemKind::Cache)));
    assert!(
        !paths
            .iter()
            .any(|(p, _)| p == "Library/Caches/com.gone.editor")
    );

    let kinds = ItemKind::ALL;
    let mut opts = options(&kinds, &[]);
    opts.min_age = Duration::ZERO;
    let result = scan(tmp.path(), &installed(), &opts);
    assert_eq!(result.fresh_leftovers, 0);
    assert!(found(tmp.path(), &result).contains(&(
        "Library/Preferences/com.gone.editor.plist".to_string(),
        ItemKind::Leftover
    )));
}

#[test]
fn stale_items_need_age_and_size() {
    let tmp = home();
    let lib = tmp.path().join("Library");
    write(&lib.join("Caches/fresh/blob"), 2 * MIB);
    let result = scan_all(tmp.path(), &installed());
    let paths = found(tmp.path(), &result);
    assert!(!paths.iter().any(|(p, _)| p == "Library/Caches/fresh"));
    assert!(!paths.iter().any(|(p, _)| p == "Library/Caches/tiny"));

    let kinds = ItemKind::ALL;
    let mut opts = options(&kinds, &[]);
    opts.min_age = Duration::ZERO;
    opts.min_size = 0;
    let result = scan(tmp.path(), &installed(), &opts);
    let paths = found(tmp.path(), &result);
    assert!(paths.contains(&("Library/Caches/fresh".to_string(), ItemKind::Cache)));
    assert!(paths.contains(&("Library/Caches/tiny".to_string(), ItemKind::Cache)));
}

#[test]
fn only_the_requested_kinds_are_searched() {
    let tmp = home();
    let result = scan(tmp.path(), &installed(), &options(&[ItemKind::Log], &[]));
    assert_eq!(
        found(tmp.path(), &result),
        [("Library/Logs/OldApp".to_string(), ItemKind::Log)]
    );
    assert!(!result.leftovers_searched);

    let result = scan(tmp.path(), &installed(), &options(&[ItemKind::Cache], &[]));
    assert!(found(tmp.path(), &result).contains(&(
        "Library/Caches/com.gone.editor".to_string(),
        ItemKind::Cache
    )));

    let result = scan(
        tmp.path(),
        &installed(),
        &options(&[ItemKind::Leftover], &[]),
    );
    let paths = found(tmp.path(), &result);
    assert_eq!(paths.len(), 4, "{paths:?}");
    assert!(paths.iter().all(|(_, kind)| *kind == ItemKind::Leftover));
}

#[test]
fn no_installed_apps_means_no_leftovers() {
    let tmp = home();
    let result = scan_all(tmp.path(), &InstalledApps::default());
    let paths = found(tmp.path(), &result);
    assert!(!result.leftovers_searched);
    assert!(
        !paths.iter().any(|(_, kind)| *kind == ItemKind::Leftover),
        "{paths:?}"
    );
    assert!(paths.contains(&(
        "Library/Caches/com.gone.editor".to_string(),
        ItemKind::Cache
    )));
}

#[test]
fn protected_and_ignored_names_are_never_offered() {
    let tmp = home();
    let result = scan_all(tmp.path(), &installed());
    assert!(
        !found(tmp.path(), &result)
            .iter()
            .any(|(p, _)| p.contains("com.apple.")),
    );

    let ignore = ["com.gone.editor".to_string(), "homebrew".to_string()];
    let result = scan(tmp.path(), &installed(), &options(&ItemKind::ALL, &ignore));
    let paths = found(tmp.path(), &result);
    assert!(!paths.iter().any(|(p, _)| p.contains("com.gone.editor")));
    assert!(!paths.iter().any(|(p, _)| p.contains("Homebrew")));
    assert!(paths.contains(&("Library/Logs/OldApp".to_string(), ItemKind::Log)));
}

#[test]
fn is_ignored_matches_whole_names_and_dotted_prefixes() {
    let ignore = ["com.example.tool".to_string(), "Homebrew".to_string()];
    for name in [
        "com.example.tool",
        "com.example.tool.plist",
        "COM.Example.Tool.savedState",
        "com.example.tool.helper",
        "homebrew",
    ] {
        assert!(is_ignored(name, &ignore), "{name}");
    }
    for name in ["com.example.toolbox", "com.example", "Homebrew-cask", "pip"] {
        assert!(!is_ignored(name, &ignore), "{name}");
    }
    assert!(!is_ignored("anything", &[]));
}

#[test]
fn hidden_entries_and_missing_locations_are_passed_over() {
    let tmp = tempfile::tempdir().unwrap();
    write(&tmp.path().join("Library/Caches/.hidden/blob"), 2 * MIB);
    age_tree(tmp.path(), 400);
    let result = scan_all(tmp.path(), &installed());
    assert!(result.items.is_empty(), "{:?}", result.items);
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
}

#[cfg(unix)]
#[test]
fn symlinks_are_never_offered_or_followed() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let outside = tmp.path().join("outside");
    write(&outside.join("cache/blob"), 2 * MIB);
    write(&outside.join("logs/app/log"), 2 * MIB);
    fs::create_dir_all(home.join("Library/Caches")).unwrap();
    symlink(outside.join("cache"), home.join("Library/Caches/linked")).unwrap();
    symlink(outside.join("logs"), home.join("Library/Logs")).unwrap();
    age_tree(&outside, 400);
    let result = scan_all(&home, &installed());
    assert!(result.items.is_empty(), "{:?}", result.items);
}

#[cfg(unix)]
#[test]
fn an_unreadable_entry_becomes_a_warning() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = home();
    let lib = tmp.path().join("Library");
    let locked = lib.join("Application Support/com.gone.editor");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let enforced = fs::read_dir(&locked).is_err();
    let result = scan_all(tmp.path(), &installed());
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    if !enforced {
        return;
    }
    assert_eq!(result.warnings.len(), 1, "{:?}", result.warnings);
    assert_eq!(result.warnings[0].path, locked);
    let paths = found(tmp.path(), &result);
    assert!(
        !paths.iter().any(|(_, kind)| *kind == ItemKind::Leftover),
        "{paths:?}"
    );
    assert_eq!(result.fresh_leftovers, 0);
    assert!(paths.contains(&("Library/Logs/OldApp".to_string(), ItemKind::Log)));
}

#[cfg(unix)]
#[test]
fn an_unreadable_location_becomes_one_warning() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = home();
    let caches = tmp.path().join("Library/Caches");
    fs::set_permissions(&caches, fs::Permissions::from_mode(0o000)).unwrap();
    let enforced = fs::read_dir(&caches).is_err();
    let result = scan_all(tmp.path(), &installed());
    fs::set_permissions(&caches, fs::Permissions::from_mode(0o755)).unwrap();
    if !enforced {
        return;
    }
    assert_eq!(result.warnings.len(), 1, "{:?}", result.warnings);
    assert_eq!(result.warnings[0].path, caches);
    let paths = found(tmp.path(), &result);
    assert!(
        !paths.iter().any(|(_, kind)| *kind == ItemKind::Leftover),
        "{paths:?}"
    );
    assert!(
        found(tmp.path(), &result).contains(&("Library/Logs/OldApp".to_string(), ItemKind::Log))
    );
}

#[cfg(unix)]
#[test]
fn an_unreadable_leftover_location_holds_back_every_leftover() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = home();
    let prefs = tmp.path().join("Library/Preferences");
    fs::set_permissions(&prefs, fs::Permissions::from_mode(0o000)).unwrap();
    let enforced = fs::read_dir(&prefs).is_err();
    let result = scan_all(tmp.path(), &installed());
    fs::set_permissions(&prefs, fs::Permissions::from_mode(0o755)).unwrap();
    if !enforced {
        return;
    }
    assert_eq!(result.warnings.len(), 1, "{:?}", result.warnings);
    assert_eq!(result.warnings[0].path, prefs);
    let paths = found(tmp.path(), &result);
    assert!(
        !paths.iter().any(|(_, kind)| *kind == ItemKind::Leftover),
        "{paths:?}"
    );
    assert!(
        !paths
            .iter()
            .any(|(p, _)| p == "Library/Caches/com.gone.editor"),
        "{paths:?}"
    );
    assert!(paths.contains(&("Library/Caches/Homebrew".to_string(), ItemKind::Cache)));
    assert!(result.leftovers_searched);
}
