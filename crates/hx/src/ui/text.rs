//! Small pieces of text that every command's output shares.

use std::path::Path;
use std::time::{Duration, SystemTime};

use hx_core::human::{display_path, format_age};

/// What row text depends on besides the row's own values.
pub struct RenderContext<'a> {
    pub now: SystemTime,
    pub cwd: Option<&'a Path>,
    pub home: Option<&'a Path>,
}

impl RenderContext<'_> {
    pub fn path(&self, path: &Path) -> String {
        display_path(path, self.cwd, self.home)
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
    fn age_text() {
        let now = SystemTime::now();
        let ctx = RenderContext {
            now,
            cwd: None,
            home: None,
        };
        let day = Duration::from_secs(86_400);
        assert_eq!(ctx.age(None), "unknown");
        assert_eq!(ctx.age(Some(now - 3 * day)), "3 days ago");
        assert_eq!(ctx.age(Some(now + day)), "today");
    }
}
