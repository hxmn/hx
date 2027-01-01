//! A date in a file name, as cameras, phones and programs write it
//! (SPEC-0010).

use std::ops::Range;

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};

struct Digits<'a> {
    text: &'a str,
    gap: &'a str,
}

/// The first date in `name`, with the time if that follows it, else with
/// midnight.
#[must_use]
pub fn find_name_date(name: &str) -> Option<NaiveDateTime> {
    let runs = split_digits(name);
    (0..runs.len()).find_map(|start| {
        let runs = runs.get(start..)?;
        let (date, rest) = take_date(runs)?;
        Some(date.and_time(take_time(rest).unwrap_or_default()))
    })
}

fn split_digits(name: &str) -> Vec<Digits<'_>> {
    let mut runs = Vec::new();
    let mut rest = name;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        let (gap, digits) = rest.split_at(start);
        let end = digits
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(digits.len());
        let (text, tail) = digits.split_at(end);
        runs.push(Digits { text, gap });
        rest = tail;
    }
    runs
}

fn take_date<'a, 'b>(runs: &'a [Digits<'b>]) -> Option<(NaiveDate, &'a [Digits<'b>])> {
    match runs {
        [first, rest @ ..] if first.text.len() == 8 => Some((parse_date(first.text)?, rest)),
        [first, ..] if first.text.len() == 14 => Some((parse_date(first.text.get(..8)?)?, runs)),
        [year, month, day, rest @ ..]
            if [year, month, day].map(|run| run.text.len()) == [4, 2, 2]
                && is_separator(month.gap)
                && month.gap == day.gap =>
        {
            let text = [year.text, month.text, day.text].concat();
            Some((parse_date(&text)?, rest))
        }
        _ => None,
    }
}

fn take_time(runs: &[Digits]) -> Option<NaiveTime> {
    match runs {
        [both, ..] if both.text.len() == 14 => parse_time(both.text.get(8..)?),
        // Nine digits are a time with milliseconds: docs/specs/SPEC-0010-media-dates.md
        [time, ..] if matches!(time.text.len(), 6 | 9) && is_time_gap(time.gap) => {
            parse_time(time.text.get(..6)?)
        }
        [hour, minute, second, ..]
            if [hour, minute, second].map(|run| run.text.len()) == [2, 2, 2]
                && is_time_gap(hour.gap)
                && is_separator(minute.gap)
                && minute.gap == second.gap =>
        {
            parse_time(&[hour.text, minute.text, second.text].concat())
        }
        _ => None,
    }
}

fn is_separator(gap: &str) -> bool {
    matches!(gap, "-" | "_" | "." | ":" | " ")
}

fn is_time_gap(gap: &str) -> bool {
    is_separator(gap) || matches!(gap, "T" | " at " | "_at_" | "-at-" | ", " | " - ")
}

fn parse_date(text: &str) -> Option<NaiveDate> {
    let number = |range: Range<usize>| text.get(range)?.parse::<u32>().ok();
    let year = i32::try_from(number(0..4)?).ok()?;
    let date = NaiveDate::from_ymd_opt(year, number(4..6)?, number(6..8)?)?;
    (1900..2100).contains(&year).then_some(date)
}

fn parse_time(text: &str) -> Option<NaiveTime> {
    let number = |range: Range<usize>| text.get(range)?.parse::<u32>().ok();
    NaiveTime::from_hms_opt(number(0..2)?, number(2..4)?, number(4..6)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(name: &str) -> Option<String> {
        Some(find_name_date(name)?.format("%F %T").to_string())
    }

    #[test]
    fn names_of_cameras_and_programs_are_understood() {
        for name in [
            "IMG_20240315_142530.jpg",
            "PXL_20240315_142530123.jpg",
            "VID_20240315_142530.mp4",
            "Screenshot_20240315-142530.png",
            "Screenshot 2024-03-15 at 14.25.30.png",
            "signal-2024-03-15-142530.jpg",
            "signal-2024-03-15-14-25-30-123.jpg",
            "2024-03-15 14.25.30.jpg",
            "20240315142530.jpg",
            "20240315T142530Z.mov",
            "7 2024_03_15_14_25_30.jpg",
        ] {
            assert_eq!(
                found(name).as_deref(),
                Some("2024-03-15 14:25:30"),
                "{name}"
            );
        }
    }

    #[test]
    fn a_name_without_a_time_means_midnight() {
        for name in [
            "IMG-20240315-WA0001.jpg",
            "2024-03-15.jpg",
            "scan 2024.03.15 page 12.pdf",
            "20240315_999999.jpg",
        ] {
            assert_eq!(
                found(name).as_deref(),
                Some("2024-03-15 00:00:00"),
                "{name}"
            );
        }
    }

    #[test]
    fn other_numbers_are_no_dates() {
        for name in [
            "IMG_0001.jpg",
            "12345678.jpg",
            "20241301.jpg",
            "20230229.jpg",
            "1710509130123.jpg",
            "120240315.jpg",
            "2024-03.jpg",
            "2024-03_15.jpg",
            "99990101.jpg",
            "фото.jpg",
            "",
        ] {
            assert_eq!(found(name), None, "{name}");
        }
    }
}
