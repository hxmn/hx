//! Deciding what in a home directory is a leftover or stale (ADR-0006).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use rayon::prelude::*;

use crate::apps::InstalledApps;
use crate::bundle_id::BundleId;
use crate::locations::{LEFTOVER_LOCATIONS, STALE_LOCATIONS, is_protected};
use crate::model::{Item, Kind, ScanWarning};
use crate::survey::{Survey, is_older_than, survey};

#[derive(Debug, Clone, Copy)]
pub struct ScanOptions<'a> {
    /// The kinds to look for.
    pub kinds: &'a [Kind],
    /// How long an item must have been untouched.
    pub min_age: Duration,
    /// Smallest cache, log, Xcode or installer item to list, in bytes.
    /// Leftovers are listed whatever their size.
    pub min_size: u64,
    pub now: SystemTime,
    /// Entry names that are never offered (see [`is_ignored`]).
    pub ignore: &'a [String],
}

#[derive(Debug, Default)]
pub struct Scan {
    /// Largest first; ties by path.
    pub items: Vec<Item>,
    pub warnings: Vec<ScanWarning>,
    /// Leftovers held back because something of the same vendor changed
    /// within `min_age`.
    pub fresh_leftovers: usize,
    /// False when leftovers were not looked for: the kind was not asked
    /// for, or no installed app is known.
    pub leftovers_searched: bool,
}

/// True when `name` is one of `ignore`, or starts with one of them followed
/// by a dot. Letter case does not matter. So `com.example.tool` also covers
/// `com.example.tool.plist` and `com.example.tool.helper`.
pub fn is_ignored(name: &str, ignore: &[String]) -> bool {
    let name = name.to_ascii_lowercase();
    ignore.iter().any(|ignored| {
        let ignored = ignored.to_ascii_lowercase();
        match name.strip_prefix(ignored.as_str()) {
            Some(rest) => rest.is_empty() || rest.starts_with('.'),
            None => false,
        }
    })
}

/// One entry of a location directory that could become an item.
struct Entry {
    path: PathBuf,
    /// Set when a leftover location recognised an identifier in the name.
    id: Option<BundleId>,
    /// The entry lies in a location that only apps write to.
    evidence: bool,
    /// Set when a stale location of an enabled kind contains the entry.
    stale: Option<Kind>,
}

impl Entry {
    /// The identifier, when no installed app shares its vendor.
    fn orphan(&self, apps: &InstalledApps) -> Option<&BundleId> {
        self.id.as_ref().filter(|id| !apps.has_vendor(id.vendor()))
    }
}

/// What is known about all entries of one vendor without an installed app.
#[derive(Default)]
struct Vendor {
    newest: Option<SystemTime>,
    unreadable: bool,
}

/// Looks through the locations under `home`. Leftovers are searched only
/// when `apps` is not empty: without a list of installed apps, everything
/// would look uninstalled.
pub fn scan(home: &Path, apps: &InstalledApps, opts: &ScanOptions) -> Scan {
    let mut out = Scan {
        leftovers_searched: opts.kinds.contains(&Kind::Leftover) && !apps.is_empty(),
        ..Default::default()
    };
    let Collected { entries, blind } =
        collect(home, opts, out.leftovers_searched, &mut out.warnings);

    // An identifier counts as an app's only when a location that proves it
    // holds an entry for exactly that identifier.
    let proven: HashSet<&str> = entries
        .iter()
        .filter(|entry| entry.evidence)
        .filter_map(|entry| entry.id.as_ref())
        .map(BundleId::key)
        .collect();

    // Only these are walked: what could be a leftover, and what could be
    // stale. Data of installed apps is never measured.
    let targets: Vec<&Entry> = entries
        .iter()
        .filter(|entry| entry.orphan(apps).is_some() || entry.stale.is_some())
        .collect();
    let surveys: Vec<Survey> = targets
        .par_iter()
        .map(|entry| survey(&entry.path))
        .collect();

    // Everything of one vendor is judged together: one recent change, or one
    // unreadable entry, holds all of it back.
    let mut vendors: HashMap<&str, Vendor> = HashMap::new();
    for (entry, found) in targets.iter().zip(&surveys) {
        if let Some(id) = entry.orphan(apps) {
            let vendor = vendors.entry(id.vendor()).or_default();
            vendor.newest = vendor.newest.max(found.newest);
            vendor.unreadable |= found.unreadable > 0;
        }
    }

    for (entry, found) in targets.iter().zip(&surveys) {
        if found.unreadable > 0 {
            out.warnings.push(ScanWarning {
                path: entry.path.clone(),
                message: format!("unreadable entries: {}", found.unreadable),
            });
            continue;
        }
        let leftover = entry.orphan(apps).filter(|id| proven.contains(id.key()));
        if let Some(id) = leftover {
            let vendor = &vendors[id.vendor()];
            if vendor.unreadable || blind {
                continue;
            }
            if is_older_than(vendor.newest, opts.now, opts.min_age) {
                out.items.push(Item {
                    path: entry.path.clone(),
                    kind: Kind::Leftover,
                    bundle_id: Some(id.as_str().to_string()),
                    last_modified: vendor.newest,
                    size_bytes: found.size_bytes,
                });
            } else {
                out.fresh_leftovers += 1;
            }
        } else if let Some(kind) = entry.stale
            && is_older_than(found.newest, opts.now, opts.min_age)
            && found.size_bytes >= opts.min_size
        {
            out.items.push(Item {
                path: entry.path.clone(),
                kind,
                bundle_id: None,
                last_modified: found.newest,
                size_bytes: found.size_bytes,
            });
        }
    }

    out.items.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.path.cmp(&b.path))
    });
    out
}

struct Collected {
    /// Sorted by path.
    entries: Vec<Entry>,
    /// A leftover location could not be listed. What is known about each
    /// vendor is then incomplete, so no leftover is offered.
    blind: bool,
}

/// Lists the locations of the enabled kinds. An entry that lies in a
/// leftover location and in a stale location is returned once, with both
/// facts set.
fn collect(
    home: &Path,
    opts: &ScanOptions,
    leftovers: bool,
    warnings: &mut Vec<ScanWarning>,
) -> Collected {
    let mut entries: BTreeMap<PathBuf, Entry> = BTreeMap::new();
    let mut blind = false;
    if leftovers {
        for location in LEFTOVER_LOCATIONS {
            let dir = home.join(location.dir);
            let listed = list(&dir, opts.ignore, warnings);
            blind |= listed.is_none();
            for (name, path, _) in listed.unwrap_or_default() {
                if let Some(id) = location.identifier(&name) {
                    let entry = Entry {
                        path: path.clone(),
                        id: Some(id),
                        evidence: location.evidence,
                        stale: None,
                    };
                    entries.insert(path, entry);
                }
            }
        }
    }
    for location in STALE_LOCATIONS {
        if !opts.kinds.contains(&location.kind) {
            continue;
        }
        let listed = list(&home.join(location.dir), opts.ignore, warnings);
        for (name, path, is_dir) in listed.unwrap_or_default() {
            if location.accepts(&name, is_dir) {
                let entry = entries.entry(path.clone()).or_insert(Entry {
                    path,
                    id: None,
                    evidence: false,
                    stale: None,
                });
                entry.stale = Some(location.kind);
            }
        }
    }
    Collected {
        entries: entries.into_values().collect(),
        blind,
    }
}

/// The entries of `dir` that may be offered: name, path, and whether the
/// entry is a directory. Symlinks, hidden entries, protected names and
/// ignored names are left out. A missing `dir`, or one that is a symlink,
/// has no entries. `None` means `dir` exists and could not be read; a
/// warning says so.
fn list(
    dir: &Path,
    ignore: &[String],
    warnings: &mut Vec<ScanWarning>,
) -> Option<Vec<(String, PathBuf, bool)>> {
    let is_real_dir = fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_dir());
    if !is_real_dir {
        return Some(Vec::new());
    }
    let read = match fs::read_dir(dir) {
        Ok(read) => read,
        Err(err) => {
            // Two tables can name the same directory; warn once.
            if !warnings.iter().any(|warning| warning.path == dir) {
                warnings.push(ScanWarning {
                    path: dir.to_path_buf(),
                    message: err.to_string(),
                });
            }
            return None;
        }
    };
    let mut listed = Vec::new();
    for entry in read.flatten() {
        // `DirEntry::file_type` does not follow symlinks.
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || is_protected(&name) || is_ignored(&name, ignore) {
            continue;
        }
        listed.push((name, entry.path(), file_type.is_dir()));
    }
    Some(listed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::survey::tests::{DAY, age_tree, write};
    use tempfile::TempDir;

    const MIB: usize = 1 << 20;

    fn options<'a>(kinds: &'a [Kind], ignore: &'a [String]) -> ScanOptions<'a> {
        ScanOptions {
            kinds,
            min_age: 30 * DAY,
            min_size: MIB as u64,
            now: SystemTime::now(),
            ignore,
        }
    }

    fn scan_all(home: &Path, apps: &InstalledApps) -> Scan {
        scan(home, apps, &options(&Kind::ALL, &[]))
    }

    /// `(path relative to home, kind)` of every item, sorted by path.
    fn found(home: &Path, scan: &Scan) -> Vec<(String, Kind)> {
        let mut found: Vec<(String, Kind)> = scan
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

    /// A home with one uninstalled app (`com.gone.editor`), one installed
    /// app (`com.kept.player`) and a tool without an app (`io.tool.cli`).
    /// Everything is 400 days old.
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
                ("Downloads/Editor-1.0.dmg".to_string(), Kind::Installer),
                (
                    "Library/Application Support/com.gone.editor".to_string(),
                    Kind::Leftover
                ),
                ("Library/Caches/Homebrew".to_string(), Kind::Cache),
                ("Library/Caches/com.gone.editor".to_string(), Kind::Leftover),
                ("Library/Caches/com.kept.player".to_string(), Kind::Cache),
                ("Library/Caches/io.tool.cli".to_string(), Kind::Cache),
                (
                    "Library/Developer/Xcode/DerivedData/Proj-abc".to_string(),
                    Kind::Xcode
                ),
                ("Library/Logs/OldApp".to_string(), Kind::Log),
                (
                    "Library/Preferences/com.gone.editor.plist".to_string(),
                    Kind::Leftover
                ),
                (
                    "Library/Saved Application State/com.gone.editor.savedState".to_string(),
                    Kind::Leftover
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
                Kind::Leftover => assert_eq!(item.bundle_id.as_deref(), Some("com.gone.editor")),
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
        // The small leftovers are listed although they are below min_size.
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
        // io.tool.cli has no entry in a location that proves an app, so its
        // data stays, and its cache is an ordinary cache.
        assert!(
            !paths
                .iter()
                .any(|(p, _)| p.contains("Application Support/io.tool.cli"))
        );
        assert!(paths.contains(&("Library/Caches/io.tool.cli".to_string(), Kind::Cache)));
    }

    #[test]
    fn a_recent_change_holds_back_the_whole_vendor() {
        let tmp = home();
        let lib = tmp.path().join("Library");
        // Another identifier of the same vendor was touched yesterday.
        write(&lib.join("Caches/com.gone.helper/blob"), 2 * MIB);
        age_tree(&lib.join("Caches/com.gone.helper"), 1);
        let result = scan_all(tmp.path(), &installed());
        let paths = found(tmp.path(), &result);
        assert!(
            !paths.iter().any(|(_, kind)| *kind == Kind::Leftover),
            "{paths:?}"
        );
        // The four entries of com.gone.editor were held back.
        assert_eq!(result.fresh_leftovers, 4);
        // Stale items of other vendors are not affected.
        assert!(paths.contains(&("Library/Caches/Homebrew".to_string(), Kind::Cache)));
        // The held-back cache is not offered as an ordinary cache either.
        assert!(
            !paths
                .iter()
                .any(|(p, _)| p == "Library/Caches/com.gone.editor")
        );

        // With no age limit everything is listed again.
        let kinds = Kind::ALL;
        let mut opts = options(&kinds, &[]);
        opts.min_age = Duration::ZERO;
        let result = scan(tmp.path(), &installed(), &opts);
        assert_eq!(result.fresh_leftovers, 0);
        assert!(found(tmp.path(), &result).contains(&(
            "Library/Preferences/com.gone.editor.plist".to_string(),
            Kind::Leftover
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

        let kinds = Kind::ALL;
        let mut opts = options(&kinds, &[]);
        opts.min_age = Duration::ZERO;
        opts.min_size = 0;
        let result = scan(tmp.path(), &installed(), &opts);
        let paths = found(tmp.path(), &result);
        assert!(paths.contains(&("Library/Caches/fresh".to_string(), Kind::Cache)));
        assert!(paths.contains(&("Library/Caches/tiny".to_string(), Kind::Cache)));
    }

    #[test]
    fn only_the_requested_kinds_are_searched() {
        let tmp = home();
        let result = scan(tmp.path(), &installed(), &options(&[Kind::Log], &[]));
        assert_eq!(
            found(tmp.path(), &result),
            [("Library/Logs/OldApp".to_string(), Kind::Log)]
        );
        assert!(!result.leftovers_searched);

        // Without the leftover kind, an uninstalled app's cache is a cache.
        let result = scan(tmp.path(), &installed(), &options(&[Kind::Cache], &[]));
        assert!(
            found(tmp.path(), &result)
                .contains(&("Library/Caches/com.gone.editor".to_string(), Kind::Cache))
        );

        // Without the cache kind, it is still a leftover.
        let result = scan(tmp.path(), &installed(), &options(&[Kind::Leftover], &[]));
        let paths = found(tmp.path(), &result);
        assert_eq!(paths.len(), 4, "{paths:?}");
        assert!(paths.iter().all(|(_, kind)| *kind == Kind::Leftover));
    }

    #[test]
    fn no_installed_apps_means_no_leftovers() {
        let tmp = home();
        let result = scan_all(tmp.path(), &InstalledApps::default());
        let paths = found(tmp.path(), &result);
        assert!(!result.leftovers_searched);
        assert!(
            !paths.iter().any(|(_, kind)| *kind == Kind::Leftover),
            "{paths:?}"
        );
        assert!(paths.contains(&("Library/Caches/com.gone.editor".to_string(), Kind::Cache)));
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
        let result = scan(tmp.path(), &installed(), &options(&Kind::ALL, &ignore));
        let paths = found(tmp.path(), &result);
        assert!(!paths.iter().any(|(p, _)| p.contains("com.gone.editor")));
        assert!(!paths.iter().any(|(p, _)| p.contains("Homebrew")));
        assert!(paths.contains(&("Library/Logs/OldApp".to_string(), Kind::Log)));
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
        // An entry that is a symlink, and a whole location that is one.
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
            return; // running as root
        }
        assert_eq!(result.warnings.len(), 1, "{:?}", result.warnings);
        assert_eq!(result.warnings[0].path, locked);
        // Nothing of that vendor is offered, and nothing counts as fresh.
        let paths = found(tmp.path(), &result);
        assert!(
            !paths.iter().any(|(_, kind)| *kind == Kind::Leftover),
            "{paths:?}"
        );
        assert_eq!(result.fresh_leftovers, 0);
        assert!(paths.contains(&("Library/Logs/OldApp".to_string(), Kind::Log)));
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_location_becomes_one_warning() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = home();
        // Library/Caches is in both tables.
        let caches = tmp.path().join("Library/Caches");
        fs::set_permissions(&caches, fs::Permissions::from_mode(0o000)).unwrap();
        let enforced = fs::read_dir(&caches).is_err();
        let result = scan_all(tmp.path(), &installed());
        fs::set_permissions(&caches, fs::Permissions::from_mode(0o755)).unwrap();
        if !enforced {
            return; // running as root
        }
        assert_eq!(result.warnings.len(), 1, "{:?}", result.warnings);
        assert_eq!(result.warnings[0].path, caches);
        // Library/Caches is a leftover location too. Without it, what is
        // known about each vendor is incomplete, so no leftover is offered.
        let paths = found(tmp.path(), &result);
        assert!(
            !paths.iter().any(|(_, kind)| *kind == Kind::Leftover),
            "{paths:?}"
        );
        assert!(
            found(tmp.path(), &result).contains(&("Library/Logs/OldApp".to_string(), Kind::Log))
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
            return; // running as root
        }
        assert_eq!(result.warnings.len(), 1, "{:?}", result.warnings);
        assert_eq!(result.warnings[0].path, prefs);
        let paths = found(tmp.path(), &result);
        assert!(
            !paths.iter().any(|(_, kind)| *kind == Kind::Leftover),
            "{paths:?}"
        );
        // The saved state still proves the app, so its cache is not offered
        // as an ordinary cache either.
        assert!(
            !paths
                .iter()
                .any(|(p, _)| p == "Library/Caches/com.gone.editor"),
            "{paths:?}"
        );
        assert!(paths.contains(&("Library/Caches/Homebrew".to_string(), Kind::Cache)));
        assert!(result.leftovers_searched);
    }
}
