//! The reference for AI agents, embedded in the binary (ADR-0003).

const OVERVIEW: &str = include_str!("../../agents-help/overview.md");
const CLEAN: &str = include_str!("../../agents-help/clean.md");

/// Which part of the reference to print.
pub enum Topic {
    /// The overview followed by every command section.
    Overview,
    Clean,
}

pub fn render(topic: Topic) -> String {
    match topic {
        Topic::Overview => format!("{OVERVIEW}\n{CLEAN}"),
        Topic::Clean => CLEAN.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Cli;
    use clap::CommandFactory;

    // The commands are not built: building would add help flags and copy
    // global flags into every subcommand.

    fn long_flags(command: &clap::Command) -> Vec<String> {
        command
            .get_arguments()
            .filter_map(|arg| arg.get_long())
            .map(|long| format!("--{long}"))
            .collect()
    }

    #[test]
    fn overview_documents_every_global_flag() {
        for flag in long_flags(&Cli::command()) {
            assert!(
                OVERVIEW.contains(&flag),
                "overview.md does not mention {flag}"
            );
        }
    }

    #[test]
    fn overview_lists_every_command() {
        for command in Cli::command().get_subcommands() {
            let name = format!("`hx {}`", command.get_name());
            assert!(OVERVIEW.contains(&name), "overview.md does not list {name}");
        }
    }

    #[test]
    fn clean_section_documents_every_flag() {
        let cli = Cli::command();
        let clean = cli.find_subcommand("clean").unwrap();
        for flag in long_flags(clean) {
            assert!(CLEAN.contains(&flag), "clean.md does not mention {flag}");
        }
    }

    #[test]
    fn clean_section_lists_every_builtin_rule() {
        for rule in hx_clean::RuleSet::builtin().rules() {
            let name = format!("`{}`", rule.name);
            assert!(CLEAN.contains(&name), "clean.md does not list rule {name}");
        }
    }

    #[test]
    fn overview_topic_includes_every_section() {
        let text = render(Topic::Overview);
        assert!(text.starts_with("# hx agent reference"));
        assert!(text.contains("\n## hx clean\n"));
    }
}
