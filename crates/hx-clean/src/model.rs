//! Values passed between the stages of `hx clean`.

use std::path::PathBuf;
use std::time::SystemTime;

/// A directory that a rule identified as regenerable.
#[derive(Debug, Clone)]
pub struct Artifact {
    /// Absolute path of the directory.
    pub path: PathBuf,
    /// The directory's own name, such as `target`.
    pub dir_name: String,
    /// Name of the rule that matched.
    pub rule: String,
    /// The parent directory.
    pub project: PathBuf,
    /// Newest modification time of the project's files, if any.
    pub last_modified: Option<SystemTime>,
    /// Disk usage in bytes; 0 until measured.
    pub size_bytes: u64,
}

/// Why a candidate was not offered for deletion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkipReason {
    /// Git tracks it, or at least one file in it.
    GitTracked,
    /// Git could not say whether it tracks it; the text says why.
    GitCheckFailed(String),
}

/// A candidate that is not offered.
#[derive(Debug, Clone)]
pub struct Skipped {
    /// Absolute path of the candidate.
    pub path: PathBuf,
    /// Why it is not offered.
    pub reason: SkipReason,
}

/// A directory that could not be read during the scan.
#[derive(Debug, Clone)]
pub struct Warning {
    /// The directory.
    pub path: PathBuf,
    /// Why it could not be read.
    pub message: String,
}
