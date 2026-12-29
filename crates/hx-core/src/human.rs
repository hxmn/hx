//! Human-readable formatting and parsing of sizes, ages and paths.

use std::path::Path;
use std::time::Duration;

const SECONDS_PER_DAY: u64 = 86_400;
const SIZE_UNITS: [(&str, u64); 4] = [
    ("TiB", 1 << 40),
    ("GiB", 1 << 30),
    ("MiB", 1 << 20),
    ("KiB", 1 << 10),
];
const SIZE_SUFFIXES: [(char, u64); 3] = [('K', 1 << 10), ('M', 1 << 20), ('G', 1 << 30)];
const AGE_SUFFIXES: [(char, u64); 4] = [('d', 1), ('w', 7), ('m', 30), ('y', 365)];

/// Formats a byte count with binary units: `512 B`, `1.5 KiB`, `12.4 GiB`.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "the result is rounded to one decimal"
)]
pub fn format_size(bytes: u64) -> String {
    match SIZE_UNITS.iter().find(|(_, divisor)| bytes >= *divisor) {
        Some((unit, divisor)) => format!("{:.1} {unit}", bytes as f64 / *divisor as f64),
        None => format!("{bytes} B"),
    }
}

/// Formats an age as `today`, `N days ago`, `N months ago` or `N years ago`.
#[must_use]
pub fn format_age(age: Duration) -> String {
    let days = age.as_secs() / SECONDS_PER_DAY;
    let (count, unit) = match days {
        0 => return "today".to_string(),
        1..30 => (days, "day"),
        30..365 => (days / 30, "month"),
        _ => (days / 365, "year"),
    };
    if count == 1 {
        format!("1 {unit} ago")
    } else {
        format!("{count} {unit}s ago")
    }
}

/// An age string that is not a whole number followed by `d`, `w`, `m` or `y`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "invalid age \"{0}\": expected a whole number followed by d, w, m or y, \
     for example 30d, 8w, 6m or 1y"
)]
pub struct ParseAgeError(pub String);

/// Parses `30d`, `8w`, `6m` (30 days each) or `1y` (365 days).
///
/// # Errors
///
/// Fails when `text` has another form or the age is too large to represent.
pub fn parse_age(text: &str) -> Result<Duration, ParseAgeError> {
    let error = || ParseAgeError(text.to_string());
    let (number, days_per_unit) = split_suffix(text, &AGE_SUFFIXES).ok_or_else(error)?;
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return Err(error());
    }
    let seconds = number
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(days_per_unit))
        .and_then(|days| days.checked_mul(SECONDS_PER_DAY))
        .ok_or_else(error)?;
    Ok(Duration::from_secs(seconds))
}

/// A size string that is not a whole number of bytes, or a whole number
/// followed by `K`, `M` or `G`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "invalid size \"{0}\": expected a whole number of bytes, or a whole number \
     followed by K, M or G, for example 500K, 1M or 2G"
)]
pub struct ParseSizeError(pub String);

/// Parses `4096` (bytes), `500K` (KiB), `1M` (MiB) or `2G` (GiB).
///
/// # Errors
///
/// Fails when `text` has another form or the size does not fit in a `u64`.
pub fn parse_size(text: &str) -> Result<u64, ParseSizeError> {
    let error = || ParseSizeError(text.to_string());
    let (number, multiplier) = split_suffix(text, &SIZE_SUFFIXES).unwrap_or((text, 1));
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return Err(error());
    }
    number
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(multiplier))
        .ok_or_else(error)
}

fn split_suffix<'a>(text: &'a str, suffixes: &[(char, u64)]) -> Option<(&'a str, u64)> {
    suffixes
        .iter()
        .find_map(|(suffix, factor)| Some((text.strip_suffix(*suffix)?, *factor)))
}

/// Shows `path` relative to `cwd` when it lies inside it, else with the home
/// directory shortened to `~`, else as is.
#[must_use]
pub fn display_path(path: &Path, current_dir: Option<&Path>, home: Option<&Path>) -> String {
    if let Some(cwd) = current_dir {
        if path == cwd {
            return ".".to_string();
        }
        if let Ok(relative) = path.strip_prefix(cwd) {
            return relative.display().to_string();
        }
    }
    if let Some(home) = home {
        if path == home {
            return "~".to_string();
        }
        if let Ok(relative) = path.strip_prefix(home) {
            return format!("~/{}", relative.display());
        }
    }
    path.display().to_string()
}

#[cfg(test)]
mod tests;
