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
mod tests {
    use super::*;

    const DAY: u64 = SECONDS_PER_DAY;
    const TIB: u64 = 1024 * 1024 * 1024 * 1024;

    #[test]
    fn sizes_have_binary_units() {
        let cases = [
            (0, "0 B"),
            (1023, "1023 B"),
            (1024, "1.0 KiB"),
            (1536, "1.5 KiB"),
            (1_048_576, "1.0 MiB"),
            (13_314_398_618, "12.4 GiB"),
            (3 * TIB, "3.0 TiB"),
            (5000 * TIB, "5000.0 TiB"),
        ];
        for (bytes, expected) in cases {
            assert_eq!(format_size(bytes), expected, "bytes = {bytes}");
        }
    }

    #[test]
    fn ages_are_rounded_down_to_a_unit() {
        let cases = [
            (0, "today"),
            (DAY - 1, "today"),
            (DAY, "1 day ago"),
            (29 * DAY, "29 days ago"),
            (30 * DAY, "1 month ago"),
            (59 * DAY, "1 month ago"),
            (60 * DAY, "2 months ago"),
            (364 * DAY, "12 months ago"),
            (365 * DAY, "1 year ago"),
            (800 * DAY, "2 years ago"),
        ];
        for (seconds, expected) in cases {
            assert_eq!(
                format_age(Duration::from_secs(seconds)),
                expected,
                "seconds = {seconds}"
            );
        }
    }

    #[test]
    fn an_age_is_a_number_and_a_unit() {
        let ok = [("30d", 30), ("8w", 56), ("6m", 180), ("1y", 365), ("0d", 0)];
        for (text, days) in ok {
            assert_eq!(
                parse_age(text),
                Ok(Duration::from_secs(days * DAY)),
                "text = {text:?}"
            );
        }
        let bad = [
            "",
            "d",
            "30",
            "30x",
            "-1d",
            "1.5d",
            " 30d",
            "30D",
            "99999999999999999999d",
        ];
        for text in bad {
            assert_eq!(
                parse_age(text),
                Err(ParseAgeError(text.to_string())),
                "text = {text:?}"
            );
        }
    }

    #[test]
    fn an_age_error_names_the_units() {
        assert_eq!(
            parse_age("6x").unwrap_err().to_string(),
            "invalid age \"6x\": expected a whole number followed by d, w, m or y, \
             for example 30d, 8w, 6m or 1y"
        );
    }

    #[test]
    fn a_size_is_a_number_with_an_optional_unit() {
        const KIB: u64 = 1024;
        let ok = [
            ("0", 0),
            ("4096", 4096),
            ("500K", 500 * KIB),
            ("1M", KIB * KIB),
            ("2G", 2 * KIB * KIB * KIB),
            ("0M", 0),
        ];
        for (text, bytes) in ok {
            assert_eq!(parse_size(text), Ok(bytes), "text = {text:?}");
        }
        let bad = [
            "",
            "K",
            "1k",
            "1m",
            "1MB",
            "1.5G",
            "-1M",
            " 1M",
            "1 M",
            "1T",
            "99999999999999999999",
            "99999999999999999G",
        ];
        for text in bad {
            assert_eq!(
                parse_size(text),
                Err(ParseSizeError(text.to_string())),
                "text = {text:?}"
            );
        }
    }

    #[test]
    fn a_size_error_names_the_units() {
        assert_eq!(
            parse_size("1k").unwrap_err().to_string(),
            "invalid size \"1k\": expected a whole number of bytes, or a whole number \
             followed by K, M or G, for example 500K, 1M or 2G"
        );
    }

    #[test]
    fn a_path_is_shown_relative_to_the_nearest_directory() {
        let cwd = Some(Path::new("/home/u/src"));
        let home = Some(Path::new("/home/u"));
        let cases = [
            ("/home/u/src", cwd, home, "."),
            ("/home/u/src/foo/target", cwd, home, "foo/target"),
            ("/home/u", cwd, home, "~"),
            ("/home/u/other/p", cwd, home, "~/other/p"),
            ("/opt/p", cwd, home, "/opt/p"),
            ("/home/u/src/foo", None, home, "~/src/foo"),
            ("/home/u/src/foo", None, None, "/home/u/src/foo"),
            ("/home/user2/p", None, home, "/home/user2/p"),
        ];
        for (path, cwd, home, expected) in cases {
            assert_eq!(
                display_path(Path::new(path), cwd, home),
                expected,
                "path = {path}"
            );
        }
    }
}
