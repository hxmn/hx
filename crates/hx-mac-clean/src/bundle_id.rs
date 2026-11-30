//! Reverse-DNS identifiers such as `com.example.Editor` (ADR-0006).

/// An identifier read from the name of a file or directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleId {
    text: String,
    key: String,
    vendor_len: usize,
}

impl BundleId {
    /// Accepts three or more labels separated by dots. A label is one or
    /// more ASCII letters, digits, `-` or `_`; the first label is at least
    /// two letters and nothing else.
    pub fn parse(text: &str) -> Option<Self> {
        let labels: Vec<&str> = text.split('.').collect();
        if labels.len() < 3 {
            return None;
        }
        let valid = |label: &&str| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        };
        if !labels.iter().all(valid) {
            return None;
        }
        let first = labels[0];
        if first.len() < 2 || !first.bytes().all(|b| b.is_ascii_alphabetic()) {
            return None;
        }
        Some(Self {
            text: text.to_string(),
            key: text.to_ascii_lowercase(),
            vendor_len: first.len() + 1 + labels[1].len(),
        })
    }

    /// The identifier as written.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The identifier in lower case, for comparing.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The first two labels in lower case: `com.example`.
    pub fn vendor(&self) -> &str {
        &self.key[..self.vendor_len]
    }
}

/// The vendor of any identifier, in lower case: its first two labels, or the
/// whole identifier when it has fewer than three.
pub fn vendor_of(id: &str) -> String {
    let lower = id.to_ascii_lowercase();
    match lower.match_indices('.').nth(1) {
        Some((second_dot, _)) => lower[..second_dot].to_string(),
        None => lower,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_reverse_dns_names() {
        for text in [
            "com.example.Editor",
            "org.videolan.vlc",
            "com.1password.1password",
            "com.example.app.helper",
            "io.github.some-user.some_app",
            "us.zoom.xos",
        ] {
            let id = BundleId::parse(text).unwrap_or_else(|| panic!("rejected {text}"));
            assert_eq!(id.as_str(), text);
        }
    }

    #[test]
    fn rejects_everything_else() {
        for text in [
            "",
            "Homebrew",
            "pip",
            "Cache.db",
            "io.mpv",
            "com.example.",
            ".com.example.app",
            "com..app",
            "com.example.My App",
            "com.example.app@2",
            "1.2.3",
            "2BUA8C4S2C.com.example.app",
            "a.example.app",
            "c0m.example.app",
        ] {
            assert!(BundleId::parse(text).is_none(), "accepted {text:?}");
        }
    }

    #[test]
    fn key_and_vendor_are_lower_case() {
        let id = BundleId::parse("com.Example.Editor.Helper").unwrap();
        assert_eq!(id.as_str(), "com.Example.Editor.Helper");
        assert_eq!(id.key(), "com.example.editor.helper");
        assert_eq!(id.vendor(), "com.example");
    }

    #[test]
    fn vendor_of_any_identifier() {
        assert_eq!(vendor_of("com.Example.Editor"), "com.example");
        assert_eq!(vendor_of("com.example.editor.helper"), "com.example");
        assert_eq!(vendor_of("io.mpv"), "io.mpv");
        assert_eq!(vendor_of("Standalone"), "standalone");
        assert_eq!(vendor_of(""), "");
        // A parsed identifier and `vendor_of` agree.
        let id = BundleId::parse("org.Mozilla.firefox").unwrap();
        assert_eq!(id.vendor(), vendor_of(id.as_str()));
    }
}
