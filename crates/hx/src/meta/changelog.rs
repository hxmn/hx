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
                return changelog.get(start..offset).map(str::trim_end);
            }
            if heading_name(line).is_some_and(|h| h.eq_ignore_ascii_case(name)) {
                start = Some(offset);
            }
        }
        offset += line.len();
    }
    changelog.get(start?..).map(str::trim_end)
}

fn heading_name(line: &str) -> Option<&str> {
    let (name, _) = line.strip_prefix("## [")?.split_once(']')?;
    Some(name)
}

/// The entry for the running version, or the unreleased notes when this
/// build predates the first release.
pub fn current_section<'a>(changelog: &'a str, version: &str) -> Option<&'a str> {
    section(changelog, version).or_else(|| section(changelog, "Unreleased"))
}

#[cfg(test)]
mod tests;
