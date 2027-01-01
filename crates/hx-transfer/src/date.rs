//! The date of a file (ADR-0018, SPEC-0010).

use std::fs::File;
use std::path::Path;
use std::time::SystemTime;

use chrono::{DateTime, Datelike, Local, NaiveDateTime, TimeZone, Timelike};
use nom_exif::{
    EntryValue, ExifDateTime, ExifTag, MediaKind, MediaParser, MediaSource, TrackInfoTag,
};

use crate::model::{DateSource, FileDate};
use crate::name_date::find_name_date;

/// The date in the metadata of a photo or video, else the one in its name,
/// else its modification time.
#[must_use]
pub fn find_date(path: &Path, modified: Option<SystemTime>) -> Option<FileDate> {
    let from = |source| {
        move |time: NaiveDateTime| FileDate {
            time: time.with_nanosecond(0).unwrap_or(time),
            source,
        }
    };
    let name = || find_name_date(&path.file_name()?.to_string_lossy());
    let modified = || Some(DateTime::<Local>::from(modified?).naive_local());
    read_date(path)
        .map(from(DateSource::Metadata))
        .or_else(|| name().map(from(DateSource::FileName)))
        .or_else(|| modified().map(from(DateSource::Modified)))
}

fn read_date(path: &Path) -> Option<NaiveDateTime> {
    let source = MediaSource::seekable(File::open(path).ok()?).ok()?;
    let mut parser = MediaParser::new();
    match source.kind() {
        MediaKind::Image => {
            let exif: nom_exif::Exif = parser.parse_exif(source).ok()?.into();
            [ExifTag::DateTimeOriginal, ExifTag::CreateDate]
                .into_iter()
                .filter_map(|tag| exif.get(tag)?.as_datetime())
                .map(ExifDateTime::into_naive)
                .find(|time| time.year() >= 1900)
        }
        MediaKind::Track => {
            let info = parser.parse_track(source).ok()?;
            let time = track_time(info.get(TrackInfoTag::CreateDate)?, &Local)?;
            // The epochs of MP4 and Unix mean "unknown": docs/specs/SPEC-0010-media-dates.md
            (time.year() > 1970).then_some(time)
        }
    }
}

fn track_time(value: &EntryValue, zone: &impl TimeZone) -> Option<NaiveDateTime> {
    Some(match value.as_datetime()? {
        ExifDateTime::Aware(time) if time.offset().local_minus_utc() == 0 => {
            time.with_timezone(zone).naive_local()
        }
        time => time.into_naive(),
    })
}

#[cfg(test)]
mod tests;
