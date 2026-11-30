//! Domain logic of `hx clean`. No terminal I/O lives here (ADR-0001).
//!
//! The stages, in the order `hx clean` runs them: [`discover()`],
//! [`retain_older_than`], [`check_git`], [`measure()`], [`delete()`].

mod builtin;
pub mod delete;
pub mod filter;
pub mod gitcheck;
pub mod measure;
pub mod model;
pub mod rules;
pub mod scan;

pub use delete::{DeleteError, delete};
pub use filter::{is_older_than, retain_older_than};
pub use gitcheck::{GitCheck, GitStatus, check_git, find_repo_root, git_status};
pub use measure::{dir_size, measure};
pub use model::{Artifact, ScanWarning, SkipReason, Skipped};
pub use rules::{CleanConfig, Rule, RuleError, RuleSet, VCS_DIRS, marker_matches};
pub use scan::{Discovery, ScanError, ScanOptions, discover};
