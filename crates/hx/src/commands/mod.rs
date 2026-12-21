//! One module per command. Each turns parsed arguments and config into calls
//! to its domain crate, and owns the command's terminal output.

pub mod clean;
pub mod dedup;
pub mod mac_clean;
pub mod shuttle;
