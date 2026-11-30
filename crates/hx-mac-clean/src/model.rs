//! Values passed between the stages of `hx mac-clean`.

use std::path::PathBuf;
use std::time::SystemTime;

/// Why an item is offered (ADR-0006).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// Data of an app that is no longer installed.
    Leftover,
    /// An entry of `~/Library/Caches`.
    Cache,
    /// An entry of `~/Library/Logs`.
    Log,
    /// Build output and device support files kept by Xcode.
    Xcode,
    /// A disk image or installer package in `~/Downloads`.
    Installer,
}

impl Kind {
    pub const ALL: [Kind; 5] = [
        Kind::Leftover,
        Kind::Cache,
        Kind::Log,
        Kind::Xcode,
        Kind::Installer,
    ];

    /// The name used on the command line, in the config file and in reports.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Leftover => "leftover",
            Kind::Cache => "cache",
            Kind::Log => "log",
            Kind::Xcode => "xcode",
            Kind::Installer => "installer",
        }
    }

    pub fn from_name(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// `leftover, cache, log, xcode, installer`
    pub fn names() -> String {
        Kind::ALL.map(Kind::name).join(", ")
    }
}

/// A file or directory offered for removal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Absolute path.
    pub path: PathBuf,
    pub kind: Kind,
    /// For a leftover: the bundle identifier in its name, as written.
    pub bundle_id: Option<String>,
    /// Newest modification time in the item's tree. For a leftover: in the
    /// trees of everything that belongs to the same vendor.
    pub last_modified: Option<SystemTime>,
    /// Disk usage in bytes.
    pub size_bytes: u64,
}

/// Something that could not be read during the scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanWarning {
    pub path: PathBuf,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_names_round_trip() {
        for kind in Kind::ALL {
            assert_eq!(Kind::from_name(kind.name()), Some(kind));
        }
        assert_eq!(Kind::from_name("caches"), None);
        assert_eq!(Kind::from_name("Cache"), None);
        assert_eq!(Kind::names(), "leftover, cache, log, xcode, installer");
    }
}
