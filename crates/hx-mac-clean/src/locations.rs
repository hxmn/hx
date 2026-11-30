//! Where `hx mac-clean` looks, relative to the home directory (ADR-0006).

use crate::bundle_id::BundleId;
use crate::model::Kind;

/// A directory whose entries are named after the bundle identifier of the
/// app that owns them.
#[derive(Debug)]
pub struct LeftoverLocation {
    pub dir: &'static str,
    /// What follows the identifier in an entry name. The empty suffix means
    /// the whole name is the identifier.
    pub suffixes: &'static [&'static str],
    /// True when only an app with windows or a sandbox writes here, so an
    /// entry proves that the identifier belonged to an app.
    pub evidence: bool,
}

impl LeftoverLocation {
    /// The identifier in `name`, if `name` has the shape this location uses.
    pub fn identifier(&self, name: &str) -> Option<BundleId> {
        self.suffixes
            .iter()
            .find_map(|suffix| name.strip_suffix(suffix).and_then(BundleId::parse))
    }
}

pub const LEFTOVER_LOCATIONS: &[LeftoverLocation] = &[
    LeftoverLocation {
        dir: "Library/Preferences",
        suffixes: &[".plist"],
        evidence: true,
    },
    LeftoverLocation {
        dir: "Library/Saved Application State",
        suffixes: &[".savedState"],
        evidence: true,
    },
    LeftoverLocation {
        dir: "Library/Containers",
        suffixes: &[""],
        evidence: true,
    },
    LeftoverLocation {
        dir: "Library/Application Scripts",
        suffixes: &[""],
        evidence: true,
    },
    LeftoverLocation {
        dir: "Library/Application Support",
        suffixes: &[""],
        evidence: false,
    },
    LeftoverLocation {
        dir: "Library/Caches",
        suffixes: &[""],
        evidence: false,
    },
    LeftoverLocation {
        dir: "Library/Logs",
        suffixes: &[""],
        evidence: false,
    },
    LeftoverLocation {
        dir: "Library/HTTPStorages",
        suffixes: &[".binarycookies", ""],
        evidence: false,
    },
    LeftoverLocation {
        dir: "Library/WebKit",
        suffixes: &[""],
        evidence: false,
    },
];

/// A directory whose entries are disposable once nothing has touched them
/// for a while.
#[derive(Debug)]
pub struct StaleLocation {
    pub kind: Kind,
    pub dir: &'static str,
    /// Empty: every entry, file or directory. Otherwise: only regular files
    /// with one of these extensions, compared without regard to case.
    pub extensions: &'static [&'static str],
}

impl StaleLocation {
    pub fn accepts(&self, name: &str, is_dir: bool) -> bool {
        if self.extensions.is_empty() {
            return true;
        }
        if is_dir {
            return false;
        }
        match name.rsplit_once('.') {
            Some((stem, extension)) => {
                !stem.is_empty()
                    && self
                        .extensions
                        .iter()
                        .any(|e| e.eq_ignore_ascii_case(extension))
            }
            None => false,
        }
    }
}

pub const STALE_LOCATIONS: &[StaleLocation] = &[
    StaleLocation {
        kind: Kind::Cache,
        dir: "Library/Caches",
        extensions: &[],
    },
    StaleLocation {
        kind: Kind::Log,
        dir: "Library/Logs",
        extensions: &[],
    },
    StaleLocation {
        kind: Kind::Xcode,
        dir: "Library/Developer/Xcode/DerivedData",
        extensions: &[],
    },
    StaleLocation {
        kind: Kind::Xcode,
        dir: "Library/Developer/Xcode/iOS DeviceSupport",
        extensions: &[],
    },
    StaleLocation {
        kind: Kind::Xcode,
        dir: "Library/Developer/Xcode/watchOS DeviceSupport",
        extensions: &[],
    },
    StaleLocation {
        kind: Kind::Xcode,
        dir: "Library/Developer/Xcode/tvOS DeviceSupport",
        extensions: &[],
    },
    StaleLocation {
        kind: Kind::Xcode,
        dir: "Library/Developer/CoreSimulator/Caches",
        extensions: &[],
    },
    StaleLocation {
        kind: Kind::Installer,
        dir: "Downloads",
        extensions: &["dmg", "pkg"],
    },
];

/// Entries whose name starts with one of these, in any letter case, are
/// never offered. They belong to macOS itself or to runtimes that have no
/// app bundle in the app directories.
pub const PROTECTED_PREFIXES: &[&str] = &[
    "com.apple.",
    "org.cups.",
    "org.python.",
    "net.java.",
    "com.oracle.",
];

pub fn is_protected(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    PROTECTED_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leftover(dir: &str) -> &'static LeftoverLocation {
        LEFTOVER_LOCATIONS
            .iter()
            .find(|l| l.dir == dir)
            .unwrap_or_else(|| panic!("no location {dir}"))
    }

    fn id_in(dir: &str, name: &str) -> Option<String> {
        leftover(dir)
            .identifier(name)
            .map(|id| id.as_str().to_string())
    }

    #[test]
    fn identifier_strips_the_location_suffix() {
        let prefs = "Library/Preferences";
        assert_eq!(
            id_in(prefs, "com.example.Editor.plist").as_deref(),
            Some("com.example.Editor")
        );
        assert_eq!(id_in(prefs, "com.example.Editor"), None);
        assert_eq!(id_in(prefs, "loginwindow.plist"), None);

        let state = "Library/Saved Application State";
        assert_eq!(
            id_in(state, "com.example.Editor.savedState").as_deref(),
            Some("com.example.Editor")
        );
        assert_eq!(id_in(state, "com.example.Editor"), None);

        let caches = "Library/Caches";
        assert_eq!(
            id_in(caches, "com.example.Editor").as_deref(),
            Some("com.example.Editor")
        );
        assert_eq!(id_in(caches, "Homebrew"), None);

        // Both a directory and a cookie file are named after the app here.
        let http = "Library/HTTPStorages";
        assert_eq!(
            id_in(http, "com.example.Editor").as_deref(),
            Some("com.example.Editor")
        );
        assert_eq!(
            id_in(http, "com.example.Editor.binarycookies").as_deref(),
            Some("com.example.Editor")
        );
    }

    #[test]
    fn tables_are_well_formed() {
        for location in LEFTOVER_LOCATIONS {
            assert!(!location.suffixes.is_empty(), "{}", location.dir);
            assert!(!location.dir.starts_with('/'), "{}", location.dir);
            // A longer suffix must come before the empty one, or the empty
            // one would always win.
            if let Some(index) = location.suffixes.iter().position(|s| s.is_empty()) {
                assert_eq!(index, location.suffixes.len() - 1, "{}", location.dir);
            }
        }
        for location in STALE_LOCATIONS {
            assert!(!location.dir.starts_with('/'), "{}", location.dir);
            assert_ne!(location.kind, Kind::Leftover, "{}", location.dir);
        }
        for kind in Kind::ALL {
            let used = kind == Kind::Leftover || STALE_LOCATIONS.iter().any(|l| l.kind == kind);
            assert!(used, "no location for {}", kind.name());
        }
        assert!(LEFTOVER_LOCATIONS.iter().any(|l| l.evidence));
        for prefix in PROTECTED_PREFIXES {
            assert!(prefix.ends_with('.'), "{prefix}");
            assert_eq!(*prefix, prefix.to_ascii_lowercase(), "{prefix}");
        }
    }

    #[test]
    fn stale_location_filters_by_extension() {
        let any = &STALE_LOCATIONS[0];
        assert!(any.accepts("whatever", true));
        assert!(any.accepts("file.bin", false));

        let downloads = STALE_LOCATIONS
            .iter()
            .find(|l| l.kind == Kind::Installer)
            .unwrap();
        assert!(downloads.accepts("Editor-1.2.dmg", false));
        assert!(downloads.accepts("Setup.PKG", false));
        assert!(!downloads.accepts("notes.txt", false));
        assert!(!downloads.accepts("dmg", false));
        assert!(!downloads.accepts(".dmg", false));
        // A directory is never an installer, whatever it is called.
        assert!(!downloads.accepts("Old.pkg", true));
    }

    #[test]
    fn protected_names() {
        assert!(is_protected("com.apple.Safari"));
        assert!(is_protected("com.apple.finder.plist"));
        assert!(is_protected("COM.APPLE.dt.Xcode"));
        assert!(is_protected("org.cups.PrintingPrefs.plist"));
        assert!(!is_protected("com.applesauce.app"));
        assert!(!is_protected("com.example.Editor"));
        assert!(!is_protected("Homebrew"));
    }
}
