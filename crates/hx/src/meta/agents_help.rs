//! The reference for AI agents, embedded in the binary (ADR-0003).

const OVERVIEW: &str = include_str!("../../agents-help/overview.md");
const CLEAN: &str = include_str!("../../agents-help/clean.md");
const MAC_CLEAN: &str = include_str!("../../agents-help/mac-clean.md");
const DEDUP: &str = include_str!("../../agents-help/dedup.md");
const PULL: &str = include_str!("../../agents-help/pull.md");
const CLONE: &str = include_str!("../../agents-help/clone.md");
const DISK_INFO: &str = include_str!("../../agents-help/disk-info.md");
const SHUTTLE: &str = include_str!("../../agents-help/shuttle.md");

/// Which part of the reference to print.
#[derive(Clone, Copy)]
pub enum Topic {
    /// The overview followed by every command section.
    Overview,
    Clean,
    MacClean,
    Dedup,
    Pull,
    Clone,
    DiskInfo,
    Shuttle,
}

pub fn reference_text(topic: Topic) -> String {
    match topic {
        Topic::Overview => {
            format!(
                "{OVERVIEW}\n{CLEAN}\n{MAC_CLEAN}\n{DEDUP}\n{PULL}\n{CLONE}\n{DISK_INFO}\n{SHUTTLE}"
            )
        }
        Topic::Clean => CLEAN.to_string(),
        Topic::MacClean => MAC_CLEAN.to_string(),
        Topic::Dedup => DEDUP.to_string(),
        Topic::Pull => PULL.to_string(),
        Topic::Clone => CLONE.to_string(),
        Topic::DiskInfo => DISK_INFO.to_string(),
        Topic::Shuttle => SHUTTLE.to_string(),
    }
}

#[cfg(test)]
mod tests;
