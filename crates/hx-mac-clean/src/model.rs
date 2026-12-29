//! Values passed between the stages of `hx mac-clean`.

use std::path::PathBuf;
use std::time::SystemTime;

/// Why an item is offered (ADR-0006).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ItemKind {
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

impl ItemKind {
    /// Every kind, in the order help and errors list them.
    pub const ALL: [ItemKind; 5] = [
        ItemKind::Leftover,
        ItemKind::Cache,
        ItemKind::Log,
        ItemKind::Xcode,
        ItemKind::Installer,
    ];

    /// The name used on the command line, in the config file and in reports.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            ItemKind::Leftover => "leftover",
            ItemKind::Cache => "cache",
            ItemKind::Log => "log",
            ItemKind::Xcode => "xcode",
            ItemKind::Installer => "installer",
        }
    }

    /// The kind called `name`, in exactly that spelling.
    #[must_use]
    pub fn from_name(name: &str) -> Option<ItemKind> {
        ItemKind::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// `leftover, cache, log, xcode, installer`
    pub fn names() -> String {
        ItemKind::ALL.map(ItemKind::name).join(", ")
    }
}

/// A file or directory offered for removal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Absolute path.
    pub path: PathBuf,
    /// Why it is offered.
    pub kind: ItemKind,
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
pub struct Warning {
    /// The file or directory.
    pub path: PathBuf,
    /// Why it could not be read.
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_names_round_trip() {
        for kind in ItemKind::ALL {
            assert_eq!(ItemKind::from_name(kind.name()), Some(kind));
        }
        assert_eq!(ItemKind::from_name("caches"), None);
        assert_eq!(ItemKind::from_name("Cache"), None);
        assert_eq!(ItemKind::names(), "leftover, cache, log, xcode, installer");
    }
}
