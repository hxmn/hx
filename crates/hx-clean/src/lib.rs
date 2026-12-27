//! Domain logic of `hx clean`. No terminal I/O lives here (ADR-0001).
//!
//! The stages, in the order `hx clean` runs them: [`scan()`],
//! [`retain_older_than`], [`check_git`], [`measure()`], [`delete()`].

mod builtin;
pub mod delete;
pub mod filter;
pub mod git_check;
pub mod measure;
pub mod model;
pub mod rules;
pub mod scan;

pub use delete::{DeleteError, delete};
pub use filter::{is_older_than, retain_older_than};
pub use git_check::{GitCheck, GitStatus, check_git, find_repository_root, read_git_status};
pub use measure::{measure, measure_dir};
pub use model::{Artifact, SkipReason, Skipped, Warning};
pub use rules::{CleanConfig, Rule, RuleError, RuleSet, VCS_DIRS, marker_matches};
pub use scan::{Scan, ScanError, ScanOptions, scan};
