//! Domain logic of `hx clean`. No terminal I/O lives here (ADR-0001).

mod builtin;
pub mod model;
pub mod rules;
pub mod scan;

pub use model::{Artifact, ScanWarning, SkipReason, Skipped};
pub use rules::{CleanConfig, Rule, RuleError, RuleSet, VCS_DIRS, marker_matches};
pub use scan::{Discovery, ScanError, ScanOptions, discover};
