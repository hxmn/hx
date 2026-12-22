//! One module per command. Each turns parsed arguments and config into calls
//! to its domain crate, and owns the command's terminal output.

pub mod clean;
pub mod dedup;
pub mod mac_clean;
pub mod pull;
pub mod shuttle;

use std::path::PathBuf;

fn canonical(path: PathBuf) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok()
}

/// Paths that a search for projects never enters: `~/Library` on macOS,
/// which holds application data.
fn default_excludes() -> Vec<PathBuf> {
    if !cfg!(target_os = "macos") {
        return Vec::new();
    }
    std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join("Library"))
        .and_then(canonical)
        .into_iter()
        .collect()
}
