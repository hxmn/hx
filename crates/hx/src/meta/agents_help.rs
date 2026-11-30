//! The reference for AI agents, embedded in the binary (ADR-0003).

const OVERVIEW: &str = include_str!("../../agents-help/overview.md");

/// Which part of the reference to print.
pub enum Topic {
    Overview,
}

pub fn render(topic: Topic) -> String {
    match topic {
        Topic::Overview => OVERVIEW.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Cli;
    use clap::CommandFactory;

    #[test]
    fn overview_documents_every_global_flag() {
        // Not built: building would add help flags and copy globals into
        // subcommands.
        for arg in Cli::command().get_arguments() {
            if let Some(long) = arg.get_long() {
                let flag = format!("--{long}");
                assert!(
                    OVERVIEW.contains(&flag),
                    "overview.md does not mention {flag}"
                );
            }
        }
    }
}
