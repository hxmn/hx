use super::*;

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
fn every_command_prints_its_section_without_its_arguments() {
    let topic =
        |args: &[&str]| requested_topic(&args.iter().map(OsString::from).collect::<Vec<_>>());
    for command in Cli::command().get_subcommands() {
        let name = command.get_name();
        let found = topic(&[name, "--agents-help"]).unwrap();
        assert_eq!(found == Topic::Overview, name == "completion", "{name}");
    }
    assert_eq!(topic(&["--agents-help"]), Some(Topic::Overview));
    assert_eq!(topic(&["clean", "--yes"]), None);
    assert_eq!(topic(&["clean", "--unknown", "--agents-help"]), None);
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
fn transfer_section_documents_every_flag_token_and_name() {
    let cli = Cli::command();
    for name in ["copy", "move"] {
        let command = cli.find_subcommand(name).unwrap();
        for flag in long_flags(command) {
            assert!(
                TRANSFER.contains(&flag),
                "copy-move.md does not mention {flag}"
            );
        }
    }
    let tokens = hx_transfer::Token::ALL.map(hx_transfer::Token::name);
    for name in tokens.iter().chain(crate::commands::transfer::REPORT_NAMES) {
        let name = format!("`{name}`");
        assert!(
            TRANSFER.contains(&name),
            "copy-move.md does not list {name}"
        );
    }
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
fn clone_section_documents_every_flag_and_status() {
    let cli = Cli::command();
    let clone = cli.find_subcommand("clone").unwrap();
    for flag in long_flags(clone) {
        assert!(CLONE.contains(&flag), "clone.md does not mention {flag}");
    }
    for name in crate::commands::clone::REPORT_NAMES {
        let name = format!("`{name}`");
        assert!(CLONE.contains(&name), "clone.md does not list {name}");
    }
}

#[test]
fn disk_info_section_documents_every_flag_and_verdict() {
    let cli = Cli::command();
    let disk_info = cli.find_subcommand("disk-info").unwrap();
    for flag in long_flags(disk_info) {
        assert!(
            DISK_INFO.contains(&flag),
            "disk-info.md does not mention {flag}"
        );
    }
    for words in crate::commands::disk_info::VERDICT_WORDS {
        let words = format!("`{words}`");
        assert!(
            DISK_INFO.contains(&words),
            "disk-info.md does not list {words}"
        );
    }
    for name in crate::commands::disk_info::REPORT_NAMES {
        let name = format!("`{name}`");
        assert!(
            DISK_INFO.contains(&name),
            "disk-info.md does not list {name}"
        );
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
    assert!(text.contains("\n## hx copy and hx move\n"));
    assert!(text.contains("\n## hx pull\n"));
    assert!(text.contains("\n## hx clone\n"));
    assert!(text.contains("\n## hx disk-info\n"));
    assert!(text.contains("\n## hx shuttle\n"));
}
