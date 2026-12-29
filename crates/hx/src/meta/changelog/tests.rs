use super::*;

const LOG: &str = "# Changelog\n\nIntro.\n\n## [Unreleased]\n\n### Added\n\n- next thing\n\n## [0.2.0] - 2027-01-01\n\n### Added\n\n- two\n\n## [0.1.0] - 2026-12-01\n\n### Added\n\n- one\n";

#[test]
fn a_section_ends_at_the_next_heading() {
    assert_eq!(
        section(LOG, "0.2.0"),
        Some("## [0.2.0] - 2027-01-01\n\n### Added\n\n- two")
    );
    assert_eq!(
        section(LOG, "0.1.0"),
        Some("## [0.1.0] - 2026-12-01\n\n### Added\n\n- one")
    );
    assert_eq!(
        section(LOG, "unreleased"),
        Some("## [Unreleased]\n\n### Added\n\n- next thing")
    );
    assert_eq!(section(LOG, "9.9.9"), None);
    assert_eq!(section(LOG, "0.1"), None);
    assert_eq!(current_section(LOG, "0.0.0"), section(LOG, "Unreleased"));
    assert_eq!(current_section(LOG, "0.1.0"), section(LOG, "0.1.0"));
    assert_eq!(section("## [1.0.0]", "1.0.0"), Some("## [1.0.0]"));
    assert_eq!(section("", "1.0.0"), None);
}

#[test]
fn embedded_changelog_has_current_entry() {
    assert!(current_section(CHANGELOG, env!("CARGO_PKG_VERSION")).is_some());
}

#[test]
fn released_version_has_its_own_section() {
    let version = env!("CARGO_PKG_VERSION");
    if version != "0.0.0" {
        assert!(
            section(CHANGELOG, version).is_some(),
            "CHANGELOG.md has no section for {version}"
        );
    }
}
