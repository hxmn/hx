//! The reference for AI agents, embedded in the binary (ADR-0003).

const OVERVIEW: &str = include_str!("../../agents-help/overview.md");
const CLEAN: &str = include_str!("../../agents-help/clean.md");
const MAC_CLEAN: &str = include_str!("../../agents-help/mac-clean.md");
const DEDUP: &str = include_str!("../../agents-help/dedup.md");
const PULL: &str = include_str!("../../agents-help/pull.md");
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
    Shuttle,
}

pub fn reference_text(topic: Topic) -> String {
    match topic {
        Topic::Overview => format!("{OVERVIEW}\n{CLEAN}\n{MAC_CLEAN}\n{DEDUP}\n{PULL}\n{SHUTTLE}"),
        Topic::Clean => CLEAN.to_string(),
        Topic::MacClean => MAC_CLEAN.to_string(),
        Topic::Dedup => DEDUP.to_string(),
        Topic::Pull => PULL.to_string(),
        Topic::Shuttle => SHUTTLE.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Cli;
    use clap::CommandFactory;

    // Built commands would repeat every global flag: docs/adrs/ADR-0003-agent-help.md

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
        for rule in hx_clean::RuleSet::from_builtin().rules() {
            let name = format!("`{}`", rule.name);
            assert!(CLEAN.contains(&name), "clean.md does not list rule {name}");
        }
    }

    #[test]
    fn mac_clean_section_documents_every_flag() {
        let cli = Cli::command();
        let mac_clean = cli.find_subcommand("mac-clean").unwrap();
        for flag in long_flags(mac_clean) {
            assert!(
                MAC_CLEAN.contains(&flag),
                "mac-clean.md does not mention {flag}"
            );
        }
    }

    #[test]
    fn mac_clean_section_lists_every_kind_and_location() {
        for kind in hx_mac_clean::ItemKind::ALL {
            let name = format!("`{}`", kind.name());
            assert!(
                MAC_CLEAN.contains(&name),
                "mac-clean.md does not list kind {name}"
            );
        }
        let leftover = hx_mac_clean::LEFTOVER_LOCATIONS.iter().map(|l| l.dir);
        let stale = hx_mac_clean::STALE_LOCATIONS.iter().map(|l| l.dir);
        for dir in leftover.chain(stale) {
            let path = format!("`~/{dir}`");
            assert!(
                MAC_CLEAN.contains(&path),
                "mac-clean.md does not list location {path}"
            );
        }
        for prefix in hx_mac_clean::PROTECTED_PREFIXES {
            let name = format!("`{prefix}`");
            assert!(
                MAC_CLEAN.contains(&name),
                "mac-clean.md does not list protected prefix {name}"
            );
        }
    }

    #[test]
    fn dedup_section_documents_every_flag_and_mode() {
        let cli = Cli::command();
        let dedup = cli.find_subcommand("dedup").unwrap();
        for flag in long_flags(dedup) {
            assert!(DEDUP.contains(&flag), "dedup.md does not mention {flag}");
        }
        for mode in hx_dedup::Mode::ALL {
            let name = format!("`{}`", mode.name());
            assert!(DEDUP.contains(&name), "dedup.md does not list mode {name}");
        }
        assert!(
            DEDUP.contains(hx_dedup::CACHE_FILE_NAME),
            "dedup.md does not name the cache file"
        );
    }

    #[test]
    fn pull_section_documents_every_flag_status_and_reason() {
        let cli = Cli::command();
        let pull = cli.find_subcommand("pull").unwrap();
        for flag in long_flags(pull) {
            assert!(PULL.contains(&flag), "pull.md does not mention {flag}");
        }
        for name in crate::commands::pull::REPORT_NAMES {
            let name = format!("`{name}`");
            assert!(PULL.contains(&name), "pull.md does not list {name}");
        }
    }

    #[test]
    fn shuttle_section_documents_every_flag() {
        let cli = Cli::command();
        let shuttle = cli.find_subcommand("shuttle").unwrap();
        for flag in long_flags(shuttle) {
            assert!(
                SHUTTLE.contains(&flag),
                "shuttle.md does not mention {flag}"
            );
        }
        for range in hx_shuttle_root::policy::PRIVATE_RANGES {
            let name = format!("`{range}`");
            assert!(SHUTTLE.contains(&name), "shuttle.md does not list {name}");
        }
    }

    #[test]
    fn overview_topic_includes_every_section() {
        let text = reference_text(Topic::Overview);
        assert!(text.starts_with("# hx agent reference"));
        assert!(text.contains("\n## hx clean\n"));
        assert!(text.contains("\n## hx mac-clean\n"));
        assert!(text.contains("\n## hx dedup\n"));
        assert!(text.contains("\n## hx pull\n"));
        assert!(text.contains("\n## hx shuttle\n"));
    }
}
