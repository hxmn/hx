//! Small pieces of text that every command's output shares.

use std::error::Error;
use std::path::Path;
use std::time::{Duration, SystemTime};

use hx_core::human::{display_path, format_age};

/// What row text depends on besides the row's own values.
pub struct RenderContext<'a> {
    pub now: SystemTime,
    pub current_dir: Option<&'a Path>,
    pub home: Option<&'a Path>,
}

impl RenderContext<'_> {
    pub fn path(&self, path: &Path) -> String {
        display_path(path, self.current_dir, self.home)
    }

    /// `3 days ago`, or `unknown` without a time. A time in the future
    /// counts as age zero.
    pub fn age(&self, last_modified: Option<SystemTime>) -> String {
        match last_modified {
            None => "unknown".to_string(),
            Some(time) => format_age(self.now.duration_since(time).unwrap_or(Duration::ZERO)),
        }
    }
}

/// The message of `error` and of everything that caused it, joined by `: `.
pub fn error_chain(error: &(dyn Error + 'static)) -> String {
    std::iter::successors(Some(error), |&error| error.source())
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(": ")
}

/// `plural(1, "directory", "directories")` is `1 directory`.
pub fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plural_picks_the_form() {
        assert_eq!(plural(0, "item", "items"), "0 items");
        assert_eq!(plural(1, "item", "items"), "1 item");
        assert_eq!(plural(2, "item", "items"), "2 items");
    }

    #[test]
    fn error_chain_names_every_cause_once() {
        let err = anyhow::Error::new(std::io::Error::other("disk full")).context("cannot save");
        assert_eq!(error_chain(err.as_ref()), "cannot save: disk full");
    }

    #[test]
    fn an_age_is_shown_in_words() {
        let now = SystemTime::now();
        let cx = RenderContext {
            now,
            current_dir: None,
            home: None,
        };
        let day = Duration::from_secs(86_400);
        assert_eq!(cx.age(None), "unknown");
        assert_eq!(cx.age(Some(now - 3 * day)), "3 days ago");
        assert_eq!(cx.age(Some(now + day)), "today");
    }
}
