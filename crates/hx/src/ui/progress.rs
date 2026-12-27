//! Progress shown on stderr while a command works.

use std::time::Duration;

/// A spinner on stderr, or a hidden one when `enabled` is false.
pub fn start_spinner(enabled: bool, message: String) -> indicatif::ProgressBar {
    if !enabled {
        return indicatif::ProgressBar::hidden();
    }
    let bar = indicatif::ProgressBar::new_spinner();
    bar.enable_steady_tick(Duration::from_millis(100));
    bar.set_message(message);
    bar
}
