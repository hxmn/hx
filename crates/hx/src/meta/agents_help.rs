//! The reference for AI agents, embedded in the binary (ADR-0003).

use std::ffi::OsString;

use clap::CommandFactory;

use crate::cli::Cli;

const OVERVIEW: &str = include_str!("../../agents-help/overview.md");
const CLEAN: &str = include_str!("../../agents-help/clean.md");
const MAC_CLEAN: &str = include_str!("../../agents-help/mac-clean.md");
const DEDUP: &str = include_str!("../../agents-help/dedup.md");
const TRANSFER: &str = include_str!("../../agents-help/copy-move.md");
const PULL: &str = include_str!("../../agents-help/pull.md");
const CLONE: &str = include_str!("../../agents-help/clone.md");
const DISK_INFO: &str = include_str!("../../agents-help/disk-info.md");
const SHUTTLE: &str = include_str!("../../agents-help/shuttle.md");

/// Which part of the reference to print.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    /// The overview followed by every command section.
    Overview,
    Clean,
    MacClean,
    Dedup,
    Transfer,
    Pull,
    Clone,
    DiskInfo,
    Shuttle,
}

/// The topic to print if `args`, without the program name, ask for the
/// reference. Required arguments of the command may be missing then.
pub fn requested_topic(args: &[OsString]) -> Option<Topic> {
    if !args.iter().any(|arg| arg == "--agents-help") {
        return None;
    }
    let matches = Cli::command()
        .no_binary_name(true)
        .ignore_errors(true)
        .try_get_matches_from(args)
        .ok()?;
    matches
        .get_flag("agents_help")
        .then(|| command_topic(matches.subcommand_name()))
}

fn command_topic(name: Option<&str>) -> Topic {
    match name {
        Some("clean") => Topic::Clean,
        Some("mac-clean") => Topic::MacClean,
        Some("dedup") => Topic::Dedup,
        Some("copy" | "move") => Topic::Transfer,
        Some("pull") => Topic::Pull,
        Some("clone") => Topic::Clone,
        Some("disk-info") => Topic::DiskInfo,
        Some("shuttle") => Topic::Shuttle,
        _ => Topic::Overview,
    }
}

pub fn reference_text(topic: Topic) -> String {
    match topic {
        Topic::Overview => {
            format!(
                "{OVERVIEW}\n{CLEAN}\n{MAC_CLEAN}\n{DEDUP}\n{TRANSFER}\n{PULL}\n{CLONE}\n{DISK_INFO}\n{SHUTTLE}"
            )
        }
        Topic::Clean => CLEAN.to_string(),
        Topic::MacClean => MAC_CLEAN.to_string(),
        Topic::Dedup => DEDUP.to_string(),
        Topic::Transfer => TRANSFER.to_string(),
        Topic::Pull => PULL.to_string(),
        Topic::Clone => CLONE.to_string(),
        Topic::DiskInfo => DISK_INFO.to_string(),
        Topic::Shuttle => SHUTTLE.to_string(),
    }
}

#[cfg(test)]
mod tests;
