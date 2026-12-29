use std::io;

use crate::ipc::error_text;
use crate::linux::LinuxError;
use crate::macos::MacosError;
use crate::policy::PolicyError;
use crate::system::ToolError;

/// Why the lock could not be taken, changed or undone.
#[derive(Debug, thiserror::Error)]
pub enum LockError {
    /// A tool is missing or failed.
    #[error(transparent)]
    Tool(#[from] ToolError),
    /// A step that only Linux has.
    #[error(transparent)]
    Linux(#[from] LinuxError),
    /// A step that only macOS has.
    #[error(transparent)]
    Macos(#[from] MacosError),
    /// hx asked for more than it may open.
    #[error(transparent)]
    Policy(#[from] PolicyError),
    /// The changes cannot be recorded, so they could not be undone.
    #[error("cannot write the state file")]
    WriteState(#[source] io::Error),
    /// Everything is undone, but the record of it stays.
    #[error("cannot remove the state file")]
    RemoveState(#[source] io::Error),
    /// A step failed, and so did undoing the earlier ones.
    #[error("{}; and undoing failed: {}", error_text(step.as_ref()), joined_texts(problems, "; "))]
    NotUndone {
        /// Why the step failed.
        step: Box<LockError>,
        /// What could not be undone.
        problems: Vec<LockError>,
    },
}

/// The texts of several errors as one.
#[must_use]
pub fn joined_texts(errors: &[LockError], separator: &str) -> String {
    let texts: Vec<String> = errors.iter().map(|error| error_text(error)).collect();
    texts.join(separator)
}
