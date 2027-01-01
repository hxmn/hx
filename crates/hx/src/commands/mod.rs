pub mod clean;
pub mod clone;
pub mod dedup;
pub mod disk_info;
pub mod mac_clean;
pub mod pull;
pub mod shuttle;
pub mod transfer;

use std::path::PathBuf;

fn canonicalize(path: PathBuf) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok()
}

fn default_excludes() -> Vec<PathBuf> {
    if !cfg!(target_os = "macos") {
        return Vec::new();
    }
    std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join("Library"))
        .and_then(canonicalize)
        .into_iter()
        .collect()
}
