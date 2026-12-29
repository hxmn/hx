//! Which apps are installed, by bundle identifier (ADR-0006).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::bundle_id::vendor_of;

const MAX_APP_DEPTH: usize = 4;
const MAX_NESTED_DEPTH: usize = 4;
const NESTED_EXTENSIONS: &[&str] = &["app", "appex", "xpc"];

/// The vendors of every bundle identifier that was found.
#[derive(Debug, Clone, Default)]
pub struct InstalledApps {
    vendors: HashSet<String>,
    bundle_count: usize,
}

impl InstalledApps {
    /// The apps with these bundle identifiers.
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
        self.bundle_count += 1;
    }

    /// `vendor` must be in lower case, as [`crate::BundleId::vendor`] is.
    #[must_use]
    pub fn has_vendor(&self, vendor: &str) -> bool {
        self.vendors.contains(vendor)
    }

    /// How many bundles with an identifier were found.
    #[must_use]
    pub fn bundle_count(&self) -> usize {
        self.bundle_count
    }

    /// Whether no app is known.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bundle_count == 0
    }
}

/// Reads the identifier of every app under `dirs`, and of the helper apps,
/// extensions and services nested in those apps. Directories that are
/// missing or unreadable are passed over.
#[must_use]
pub fn find_apps(dirs: &[PathBuf]) -> InstalledApps {
    let mut apps = InstalledApps::default();
    for dir in dirs {
        walk_app_dir(dir, MAX_APP_DEPTH, &mut apps);
    }
    apps
}

fn walk_app_dir(dir: &Path, levels: usize, apps: &mut InstalledApps) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        let path = entry.path();
        if has_extension(&path, &["app"]) {
            // Follows symlinks, because Safari is one: docs/specs/SPEC-0004-macos.md
            if path.is_dir() {
                record_bundle(&path, apps);
                walk_bundle(&path, MAX_NESTED_DEPTH, apps);
            }
        } else if levels > 1 && is_real_dir(&entry) {
            walk_app_dir(&path, levels - 1, apps);
        }
    }
}

fn walk_bundle(dir: &Path, levels: usize, apps: &mut InstalledApps) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        if !is_real_dir(&entry) {
            continue;
        }
        let path = entry.path();
        if has_extension(&path, NESTED_EXTENSIONS) {
            record_bundle(&path, apps);
        }
        if levels > 1 {
            walk_bundle(&path, levels - 1, apps);
        }
    }
}

fn is_real_dir(entry: &fs::DirEntry) -> bool {
    entry.file_type().is_ok_and(|t| t.is_dir())
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| extensions.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

fn record_bundle(bundle: &Path, apps: &mut InstalledApps) {
    if let Some(id) = read_bundle_id(bundle) {
        apps.add(&id);
    }
}

// macOS and iOS layouts keep the file in different places: docs/specs/SPEC-0004-macos.md
fn read_bundle_id(bundle: &Path) -> Option<String> {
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
pub(crate) mod tests;
