//! Values passed between the stages of `hx clean`.

use std::path::PathBuf;
use std::time::SystemTime;

/// A directory that a rule identified as regenerable.
#[derive(Debug, Clone)]
pub struct Artifact {
    /// Absolute path of the directory.
    pub path: PathBuf,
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
    GitTracked,
    GitCheckFailed(String),
}

#[derive(Debug, Clone)]
pub struct Skipped {
    pub artifact: Artifact,
    pub reason: SkipReason,
}

/// A directory that could not be read during the scan.
#[derive(Debug, Clone)]
pub struct ScanWarning {
    pub path: PathBuf,
    pub message: String,
}
