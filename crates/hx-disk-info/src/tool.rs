//! Running the programs that know more than the system tells.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

// A fixed list, because root runs them: docs/adrs/ADR-0016-disk-info-sources-root-and-tests.md
const TOOL_DIRS: &[&str] = &[
    "/usr/sbin",
    "/usr/bin",
    "/sbin",
    "/bin",
    "/usr/local/sbin",
    "/usr/local/bin",
    "/opt/homebrew/sbin",
    "/opt/homebrew/bin",
    "/home/linuxbrew/.linuxbrew/sbin",
    "/home/linuxbrew/.linuxbrew/bin",
    "/run/current-system/sw/bin",
];

pub fn find_tool(name: &str) -> Option<PathBuf> {
    let mut candidates = TOOL_DIRS.iter().map(|dir| Path::new(dir).join(name));
    candidates.find(|path| path.is_file())
}

pub fn run_tool(tool: &Path, args: &[&str]) -> io::Result<Output> {
    Command::new(tool)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
}
