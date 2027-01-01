//! Domain logic of `hx clean`. No terminal I/O lives here (ADR-0001).
//!
//! The stages, in the order `hx clean` runs them: [`scan()`],
//! [`retain_older_than`], [`check_git`], [`measure()`], [`delete()`]. With
//! `--zero-bytes`: [`scan_files`], [`is_older_than`], [`find_zero_files`],
//! [`check_git`], [`delete_zero_file`].

mod builtin;
pub mod delete;
pub mod files;
pub mod filter;
pub mod git_check;
pub mod measure;
pub mod model;
pub mod rules;
pub mod scan;
pub mod zero;

pub use delete::{DeleteError, delete};
pub use files::{FileScan, scan_files};
pub use filter::{is_older_than, retain_older_than};
pub use git_check::{GitCheck, GitStatus, check_git, find_repository_root, read_git_status};
pub use measure::{measure, measure_dir};
pub use model::{Artifact, ScannedFile, SkipReason, Skipped, Warning};
pub use rules::{CleanConfig, Rule, RuleError, RuleSet, VCS_DIRS, marker_matches};
pub use scan::{Scan, ScanError, ScanOptions, resolve_roots, scan};
pub use zero::{ZeroError, ZeroFiles, delete_zero_file, find_zero_files, has_only_zeros};
