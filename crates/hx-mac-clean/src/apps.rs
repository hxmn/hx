//! Which apps are installed, by bundle identifier (ADR-0006).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::bundle_id::vendor_of;

/// An app is found at most this many levels below an app directory:
/// `/Applications/Utilities/Vendor/Suite/Tool.app` is at level four.
const OUTER_DEPTH: usize = 4;
/// A bundle nested in an app is found at most this many levels below the
/// app: `Editor.app/Contents/Library/LoginItems/Helper.app` is at level four.
const INNER_DEPTH: usize = 4;
/// Nested bundles that have an identifier of their own.
const NESTED_EXTENSIONS: &[&str] = &["app", "appex", "xpc"];

/// The vendors of every bundle identifier that was found.
#[derive(Debug, Clone, Default)]
pub struct InstalledApps {
    vendors: HashSet<String>,
    bundles: usize,
}

impl InstalledApps {
    pub fn from_ids<I, S>(ids: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut apps = Self::default();
        for id in ids {
            apps.add(id.as_ref());
        }
        apps
    }

    fn add(&mut self, id: &str) {
        self.vendors.insert(vendor_of(id));
        self.bundles += 1;
    }

    /// `vendor` must be in lower case, as [`crate::BundleId::vendor`] is.
    pub fn has_vendor(&self, vendor: &str) -> bool {
        self.vendors.contains(vendor)
    }

    /// How many bundles with an identifier were found.
    pub fn bundles(&self) -> usize {
        self.bundles
    }

    pub fn is_empty(&self) -> bool {
        self.bundles == 0
    }
}

/// Reads the identifier of every app under `dirs`, and of the helper apps,
/// extensions and services nested in those apps. Directories that are
/// missing or unreadable are passed over.
pub fn discover_apps(dirs: &[PathBuf]) -> InstalledApps {
    let mut apps = InstalledApps::default();
    for dir in dirs {
        walk_outer(dir, OUTER_DEPTH, &mut apps);
    }
    apps
}

fn walk_outer(dir: &Path, levels: usize, apps: &mut InstalledApps) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        let path = entry.path();
        if has_extension(&path, &["app"]) {
            // `Path::is_dir` follows symlinks on purpose: an app that is a
            // symlink (Safari on recent macOS) is still installed.
            if path.is_dir() {
                record(&path, apps);
                walk_inner(&path, INNER_DEPTH, apps);
            }
        } else if levels > 1 && is_real_dir(&entry) {
            walk_outer(&path, levels - 1, apps);
        }
    }
}

fn walk_inner(dir: &Path, levels: usize, apps: &mut InstalledApps) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        if !is_real_dir(&entry) {
            continue;
        }
        let path = entry.path();
        if has_extension(&path, NESTED_EXTENSIONS) {
            record(&path, apps);
        }
        if levels > 1 {
            walk_inner(&path, levels - 1, apps);
        }
    }
}

/// True for a directory that is not a symlink.
fn is_real_dir(entry: &fs::DirEntry) -> bool {
    entry.file_type().map(|t| t.is_dir()).unwrap_or(false)
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| extensions.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

fn record(bundle: &Path, apps: &mut InstalledApps) {
    if let Some(id) = bundle_identifier(bundle) {
        apps.add(&id);
    }
}

/// `CFBundleIdentifier` from the bundle's `Info.plist`, which is XML or
/// binary. macOS bundles keep the file in `Contents`; bundles in the iOS
/// layout keep it at the top.
fn bundle_identifier(bundle: &Path) -> Option<String> {
    ["Contents/Info.plist", "Info.plist"]
        .iter()
        .find_map(|relative| {
            let value = plist::Value::from_file(bundle.join(relative)).ok()?;
            let id = value
                .as_dictionary()?
                .get("CFBundleIdentifier")?
                .as_string()?;
            (!id.is_empty()).then(|| id.to_string())
        })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Writes an XML `Info.plist` that names `id`.
    pub(crate) fn write_info(path: &Path, id: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
             \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\">\n<dict>\n\
             \t<key>CFBundleName</key>\n\t<string>Test</string>\n\
             \t<key>CFBundleIdentifier</key>\n\t<string>{id}</string>\n\
             </dict>\n</plist>\n"
        );
        fs::write(path, text).unwrap();
    }

    /// Creates `<dir>/<name>` as an app bundle with identifier `id`.
    pub(crate) fn make_app(dir: &Path, name: &str, id: &str) -> PathBuf {
        let app = dir.join(name);
        write_info(&app.join("Contents/Info.plist"), id);
        app
    }

    #[test]
    fn finds_apps_and_their_vendors() {
        let tmp = tempfile::tempdir().unwrap();
        let apps_dir = tmp.path().join("Applications");
        make_app(&apps_dir, "Editor.app", "com.Example.Editor");
        make_app(&apps_dir.join("Utilities"), "Tool.app", "org.tools.tool");
        let apps = discover_apps(&[apps_dir]);
        assert_eq!(apps.bundles(), 2);
        assert!(apps.has_vendor("com.example"));
        assert!(apps.has_vendor("org.tools"));
        assert!(!apps.has_vendor("com.other"));
        assert!(!apps.is_empty());
    }

    #[test]
    fn searches_folders_to_a_limited_depth() {
        let tmp = tempfile::tempdir().unwrap();
        let apps_dir = tmp.path().join("Applications");
        make_app(&apps_dir.join("a/b/c"), "Deep.app", "com.deep.app");
        make_app(&apps_dir.join("a/b/c/d"), "TooDeep.app", "com.toodeep.app");
        let apps = discover_apps(&[apps_dir]);
        assert!(apps.has_vendor("com.deep"));
        assert!(!apps.has_vendor("com.toodeep"));
    }

    #[test]
    fn finds_nested_bundles() {
        let tmp = tempfile::tempdir().unwrap();
        let apps_dir = tmp.path().join("Applications");
        let app = make_app(&apps_dir, "Suite.app", "com.suite.main");
        write_info(
            &app.join("Contents/MacOS/Desktop.app/Contents/Info.plist"),
            "com.electron.desktop",
        );
        write_info(
            &app.join("Contents/PlugIns/Share.appex/Contents/Info.plist"),
            "net.share.extension",
        );
        write_info(
            &app.join("Contents/XPCServices/Worker.xpc/Contents/Info.plist"),
            "dev.worker.service",
        );
        write_info(
            &app.join("Contents/Library/LoginItems/Helper.app/Contents/Info.plist"),
            "io.helper.login",
        );
        // Too deep, and a framework is not a nested bundle we read.
        write_info(
            &app.join("Contents/a/b/c/d/Far.app/Contents/Info.plist"),
            "com.far.app",
        );
        write_info(
            &app.join("Contents/Frameworks/Kit.framework/Resources/Info.plist"),
            "org.kit.framework",
        );
        let apps = discover_apps(&[apps_dir]);
        for vendor in [
            "com.suite",
            "com.electron",
            "net.share",
            "dev.worker",
            "io.helper",
        ] {
            assert!(apps.has_vendor(vendor), "missing {vendor}");
        }
        assert!(!apps.has_vendor("com.far"));
        assert!(!apps.has_vendor("org.kit"));
        assert_eq!(apps.bundles(), 5);
    }

    #[test]
    fn reads_binary_plists_and_the_ios_layout() {
        let tmp = tempfile::tempdir().unwrap();
        let apps_dir = tmp.path().join("Applications");

        let binary = apps_dir.join("Binary.app/Contents");
        fs::create_dir_all(&binary).unwrap();
        let mut dict = plist::Dictionary::new();
        dict.insert(
            "CFBundleIdentifier".to_string(),
            plist::Value::String("com.binary.app".to_string()),
        );
        plist::Value::Dictionary(dict)
            .to_file_binary(binary.join("Info.plist"))
            .unwrap();

        // An iOS app: the outer bundle has no Info.plist of its own.
        write_info(
            &apps_dir.join("Phone.app/Wrapper/Phone.app/Info.plist"),
            "com.phone.app",
        );

        let apps = discover_apps(&[apps_dir]);
        assert!(apps.has_vendor("com.binary"));
        assert!(apps.has_vendor("com.phone"));
        assert_eq!(apps.bundles(), 2);
    }

    #[test]
    fn passes_over_what_it_cannot_use() {
        let tmp = tempfile::tempdir().unwrap();
        let apps_dir = tmp.path().join("Applications");
        // Not a bundle: a plain file with the right extension.
        fs::create_dir_all(&apps_dir).unwrap();
        fs::write(apps_dir.join("File.app"), b"x").unwrap();
        // No Info.plist, a broken one, and one without an identifier.
        fs::create_dir_all(apps_dir.join("Empty.app/Contents")).unwrap();
        fs::create_dir_all(apps_dir.join("Broken.app/Contents")).unwrap();
        fs::write(
            apps_dir.join("Broken.app/Contents/Info.plist"),
            b"not a plist",
        )
        .unwrap();
        fs::create_dir_all(apps_dir.join("Anonymous.app/Contents")).unwrap();
        fs::write(
            apps_dir.join("Anonymous.app/Contents/Info.plist"),
            "<plist version=\"1.0\"><dict><key>CFBundleName</key><string>x</string></dict></plist>",
        )
        .unwrap();
        let apps = discover_apps(&[apps_dir, tmp.path().join("missing")]);
        assert!(apps.is_empty());
        assert_eq!(apps.bundles(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn follows_a_symlink_to_an_app_but_not_to_a_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let elsewhere = tmp.path().join("elsewhere");
        make_app(&elsewhere, "Linked.app", "com.linked.app");
        make_app(&elsewhere.join("folder"), "Hidden.app", "com.hidden.app");
        let apps_dir = tmp.path().join("Applications");
        fs::create_dir_all(&apps_dir).unwrap();
        std::os::unix::fs::symlink(elsewhere.join("Linked.app"), apps_dir.join("Linked.app"))
            .unwrap();
        std::os::unix::fs::symlink(elsewhere.join("folder"), apps_dir.join("folder")).unwrap();
        let apps = discover_apps(&[apps_dir]);
        assert!(apps.has_vendor("com.linked"));
        assert!(!apps.has_vendor("com.hidden"));
    }

    #[test]
    fn from_ids_builds_the_same_set() {
        let apps = InstalledApps::from_ids(["com.example.Editor", "io.mpv"]);
        assert_eq!(apps.bundles(), 2);
        assert!(apps.has_vendor("com.example"));
        assert!(apps.has_vendor("io.mpv"));
        assert!(InstalledApps::from_ids(Vec::<String>::new()).is_empty());
    }
}
