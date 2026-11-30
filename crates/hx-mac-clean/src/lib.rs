//! Domain logic of `hx mac-clean`. No terminal I/O lives here (ADR-0001).

pub mod apps;
pub mod bundle_id;
pub mod locations;
pub mod model;
pub mod survey;

pub use apps::{InstalledApps, discover_apps};
pub use bundle_id::{BundleId, vendor_of};
pub use locations::{
    LEFTOVER_LOCATIONS, LeftoverLocation, PROTECTED_PREFIXES, STALE_LOCATIONS, StaleLocation,
    is_protected,
};
pub use model::{Item, Kind, ScanWarning};
pub use survey::{Survey, is_older_than, survey};
