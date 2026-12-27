//! The changelog embedded in the binary (ADR-0002).

pub const CHANGELOG: &str = include_str!("../../../../CHANGELOG.md");

/// The section of `changelog` called `name`, in any letter case, with its
/// heading.
pub fn section<'a>(changelog: &'a str, name: &str) -> Option<&'a str> {
    let mut start: Option<usize> = None;
    let mut offset = 0;
    for line in changelog.split_inclusive('\n') {
        if line.starts_with("## ") {
            if let Some(start) = start {
                return Some(changelog[start..offset].trim_end());
            }
            if heading_name(line).is_some_and(|h| h.eq_ignore_ascii_case(name)) {
                start = Some(offset);
            }
        }
        offset += line.len();
    }
    start.map(|start| changelog[start..].trim_end())
}

fn heading_name(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("## [")?;
    let end = rest.find(']')?;
    Some(&rest[..end])
}

/// The entry for the running version, or the unreleased notes when this
/// build predates the first release.
pub fn current_section<'a>(changelog: &'a str, version: &str) -> Option<&'a str> {
    section(changelog, version).or_else(|| section(changelog, "Unreleased"))
}

#[cfg(test)]
mod tests {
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
}
