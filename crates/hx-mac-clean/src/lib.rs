//! Domain logic of `hx mac-clean`. No terminal I/O lives here (ADR-0001).

pub mod apps;
pub mod bundle_id;
pub mod config;
pub mod delete;
pub mod locations;
pub mod model;
pub mod scan;
pub mod survey;

pub use apps::{InstalledApps, discover_apps};
pub use bundle_id::{BundleId, vendor_of};
pub use config::{ConfigError, MacCleanConfig};
pub use delete::{DeleteError, delete};
pub use locations::{
    LEFTOVER_LOCATIONS, LeftoverLocation, PROTECTED_PREFIXES, STALE_LOCATIONS, StaleLocation,
    is_protected,
};
pub use model::{Item, Kind, ScanWarning};
pub use scan::{Scan, ScanOptions, is_ignored, scan};
pub use survey::{Survey, is_older_than, survey};
