//! Deciding what in a home directory is a leftover or stale (ADR-0006).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use rayon::prelude::*;

use crate::apps::InstalledApps;
use crate::bundle_id::BundleId;
use crate::locations::{LEFTOVER_LOCATIONS, STALE_LOCATIONS, is_protected};
use crate::model::{Item, ItemKind, Warning};
use crate::survey::{Survey, is_older_than, survey};

/// What to look for.
#[derive(Debug, Clone, Copy)]
pub struct ScanOptions<'a> {
    /// The kinds to look for.
    pub kinds: &'a [ItemKind],
    /// How long an item must have been untouched.
    pub min_age: Duration,
    /// Smallest cache, log, Xcode or installer item to list, in bytes.
    /// Leftovers are listed whatever their size.
    pub min_size: u64,
    /// The time ages are measured against.
    pub now: SystemTime,
    /// Entry names that are never offered (see [`is_ignored`]).
    pub ignore: &'a [String],
}

/// What a scan of the home directory found.
#[derive(Debug, Default)]
pub struct Scan {
    /// Largest first; ties by path.
    pub items: Vec<Item>,
    /// What could not be read.
    pub warnings: Vec<Warning>,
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
#[must_use]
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

struct Candidate {
    path: PathBuf,
    bundle_id: Option<BundleId>,
    proves_app: bool,
    stale_kind: Option<ItemKind>,
}

impl Candidate {
    fn uninstalled_id(&self, apps: &InstalledApps) -> Option<&BundleId> {
        self.bundle_id
            .as_ref()
            .filter(|id| !apps.has_vendor(id.vendor()))
    }
}

#[derive(Default)]
struct VendorActivity {
    last_modified: Option<SystemTime>,
    unreadable: bool,
}

/// Finds the leftovers and stale items under `home`. Leftovers are searched
/// only when `apps` is not empty.
pub fn scan(home: &Path, apps: &InstalledApps, options: &ScanOptions) -> Scan {
    let mut scan = Scan {
        leftovers_searched: options.kinds.contains(&ItemKind::Leftover) && !apps.is_empty(),
        ..Default::default()
    };
    let Collected {
        candidates,
        incomplete,
    } = collect_candidates(home, options, scan.leftovers_searched, &mut scan.warnings);

    // Command-line tools have data but no app: docs/adrs/ADR-0006-mac-clean-detection-and-safety.md
    let proven: HashSet<&str> = candidates
        .iter()
        .filter(|candidate| candidate.proves_app)
        .filter_map(|candidate| candidate.bundle_id.as_ref())
        .map(BundleId::key)
        .collect();

    let targets: Vec<&Candidate> = candidates
        .iter()
        .filter(|candidate| {
            candidate.uninstalled_id(apps).is_some() || candidate.stale_kind.is_some()
        })
        .collect();
    let surveys: Vec<Survey> = targets
        .par_iter()
        .map(|candidate| survey(&candidate.path))
        .collect();

    // One recent change holds back the whole vendor: docs/adrs/ADR-0006-mac-clean-detection-and-safety.md
    let mut vendors: HashMap<&str, VendorActivity> = HashMap::new();
    for (candidate, found) in targets.iter().zip(&surveys) {
        if let Some(id) = candidate.uninstalled_id(apps) {
            let vendor = vendors.entry(id.vendor()).or_default();
            vendor.last_modified = vendor.last_modified.max(found.last_modified);
            vendor.unreadable |= found.unreadable > 0;
        }
    }

    for (candidate, found) in targets.iter().zip(&surveys) {
        if found.unreadable > 0 {
            scan.warnings.push(Warning {
                path: candidate.path.clone(),
                message: format!("unreadable entries: {}", found.unreadable),
            });
            continue;
        }
        let leftover = candidate
            .uninstalled_id(apps)
            .filter(|id| proven.contains(id.key()));
        if let Some(id) = leftover {
            let Some(vendor) = vendors.get(id.vendor()) else {
                continue;
            };
            if vendor.unreadable || incomplete {
                continue;
            }
            if is_older_than(vendor.last_modified, options.now, options.min_age) {
                scan.items.push(Item {
                    path: candidate.path.clone(),
                    kind: ItemKind::Leftover,
                    bundle_id: Some(id.as_str().to_string()),
                    last_modified: vendor.last_modified,
                    size_bytes: found.size_bytes,
                });
            } else {
                scan.fresh_leftovers += 1;
            }
        } else if let Some(kind) = candidate.stale_kind
            && is_older_than(found.last_modified, options.now, options.min_age)
            && found.size_bytes >= options.min_size
        {
            scan.items.push(Item {
                path: candidate.path.clone(),
                kind,
                bundle_id: None,
                last_modified: found.last_modified,
                size_bytes: found.size_bytes,
            });
        }
    }

    scan.items.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.path.cmp(&b.path))
    });
    scan
}

struct Collected {
    candidates: Vec<Candidate>,
    incomplete: bool,
}

fn collect_candidates(
    home: &Path,
    options: &ScanOptions,
    with_leftovers: bool,
    warnings: &mut Vec<Warning>,
) -> Collected {
    let mut candidates: BTreeMap<PathBuf, Candidate> = BTreeMap::new();
    let mut incomplete = false;
    if with_leftovers {
        for location in LEFTOVER_LOCATIONS {
            let dir = home.join(location.dir);
            let listed = list_entries(&dir, options.ignore, warnings);
            incomplete |= listed.is_none();
            for (name, path, _) in listed.unwrap_or_default() {
                if let Some(id) = location.bundle_id(&name) {
                    let candidate = Candidate {
                        path: path.clone(),
                        bundle_id: Some(id),
                        proves_app: location.proves_app,
                        stale_kind: None,
                    };
                    candidates.insert(path, candidate);
                }
            }
        }
    }
    for location in STALE_LOCATIONS {
        if !options.kinds.contains(&location.kind) {
            continue;
        }
        let listed = list_entries(&home.join(location.dir), options.ignore, warnings);
        for (name, path, is_dir) in listed.unwrap_or_default() {
            if location.accepts(&name, is_dir) {
                let candidate = candidates.entry(path.clone()).or_insert(Candidate {
                    path,
                    bundle_id: None,
                    proves_app: false,
                    stale_kind: None,
                });
                candidate.stale_kind = Some(location.kind);
            }
        }
    }
    Collected {
        candidates: candidates.into_values().collect(),
        incomplete,
    }
}

fn list_entries(
    dir: &Path,
    ignore: &[String],
    warnings: &mut Vec<Warning>,
) -> Option<Vec<(String, PathBuf, bool)>> {
    let is_real_dir = fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_dir());
    if !is_real_dir {
        return Some(Vec::new());
    }
    let read = match fs::read_dir(dir) {
        Ok(read) => read,
        Err(err) => {
            if !warnings.iter().any(|warning| warning.path == dir) {
                warnings.push(Warning {
                    path: dir.to_path_buf(),
                    message: err.to_string(),
                });
            }
            return None;
        }
    };
    let mut listed = Vec::new();
    for entry in read.flatten() {
        // Does not follow symlinks: docs/adrs/ADR-0006-mac-clean-detection-and-safety.md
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
mod tests;
