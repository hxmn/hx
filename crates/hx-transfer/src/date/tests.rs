use super::*;
use chrono::FixedOffset;
use std::fs;
use std::time::Duration;

const ORIGINAL: u16 = 0x9003;
const DIGITIZED: u16 = 0x9004;

fn tiff(tag: u16, date: &str) -> Vec<u8> {
    let mut bytes = b"II*\0\x08\0\0\0".to_vec();
    let mut push_dir = |tag: u16, kind: u16, count: u32, value: u32| {
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(tag.to_le_bytes());
        bytes.extend(kind.to_le_bytes());
        bytes.extend(count.to_le_bytes());
        bytes.extend(value.to_le_bytes());
        bytes.extend(0u32.to_le_bytes());
    };
    push_dir(0x8769, 4, 1, 26);
    push_dir(tag, 2, 20, 44);
    bytes.extend(date.as_bytes());
    bytes.resize(200, 0);
    bytes
}

fn jpeg(tag: u16, date: &str) -> Vec<u8> {
    let mut segment = b"Exif\0\0".to_vec();
    segment.extend(tiff(tag, date));
    let mut bytes = b"\xff\xd8\xff\xe1".to_vec();
    bytes.extend(u16::try_from(segment.len() + 2).unwrap().to_be_bytes());
    bytes.extend(segment);
    bytes.extend(b"\xff\xd9");
    bytes
}

fn mp4(seconds: u32) -> Vec<u8> {
    let mut mvhd = vec![0; 4];
    mvhd.extend(seconds.to_be_bytes());
    mvhd.extend([0; 4]);
    mvhd.extend(1000u32.to_be_bytes());
    mvhd.resize(100, 0);
    let boxed = |name: &[u8], body: &[u8]| {
        let length = u32::try_from(body.len() + 8).unwrap();
        [&length.to_be_bytes(), name, body].concat()
    };
    let mut bytes = boxed(b"ftyp", b"isom\0\0\x02\0isommp42");
    bytes.extend(boxed(b"moov", &boxed(b"mvhd", &mvhd)));
    bytes
}

fn found(name: &str, content: &[u8]) -> (String, DateSource) {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join(name);
    fs::write(&path, content).unwrap();
    let modified = SystemTime::UNIX_EPOCH + Duration::from_millis(1_000_000_000_500);
    let date = find_date(&path, Some(modified)).unwrap();
    assert_eq!(date.time.nanosecond(), 0);
    (date.time.format("%F %T").to_string(), date.source)
}

#[test]
fn a_photo_has_the_time_of_its_camera() {
    let expected = ("2019-12-31 23:59:58".to_string(), DateSource::Metadata);
    let date = "2019:12:31 23:59:58";
    assert_eq!(found("20240315.jpg", &jpeg(ORIGINAL, date)), expected);
    assert_eq!(found("a.jpg", &jpeg(DIGITIZED, date)), expected);
    assert_eq!(found("a.tiff", &tiff(ORIGINAL, date)), expected);
}

#[test]
fn a_video_has_the_time_of_this_computer() {
    let seconds = 2_082_844_800 + 1_600_000_000;
    let local = DateTime::from_timestamp(1_600_000_000, 0)
        .unwrap()
        .with_timezone(&Local);
    assert_eq!(
        found("a.mp4", &mp4(seconds)),
        (local.format("%F %T").to_string(), DateSource::Metadata)
    );
}

#[test]
fn utc_becomes_local_time_and_an_offset_is_kept() {
    let zone = FixedOffset::east_opt(9 * 3600).unwrap();
    let shown = |text: &str| {
        let value = EntryValue::DateTime(DateTime::parse_from_rfc3339(text).unwrap());
        track_time(&value, &zone).unwrap().to_string()
    };
    assert_eq!(shown("2019-12-31T20:00:00Z"), "2020-01-01 05:00:00");
    assert_eq!(shown("2019-12-31T20:00:00+02:00"), "2019-12-31 20:00:00");
}

#[test]
fn a_date_that_was_never_set_does_not_count() {
    let by_name = ("2024-03-15 00:00:00".to_string(), DateSource::FileName);
    let zeros = "0000:00:00 00:00:00";
    assert_eq!(found("20240315.jpg", &jpeg(ORIGINAL, zeros)), by_name);
    assert_eq!(found("20240315.mp4", &mp4(0)), by_name);
}

#[test]
fn other_files_have_the_date_of_their_name_or_modification() {
    assert_eq!(found("2024-03-15.txt", b"text").1, DateSource::FileName);
    let (date, source) = found("notes.txt", b"text");
    assert_eq!(source, DateSource::Modified);
    assert!(date.starts_with("2001-09-0"), "{date}");
    assert_eq!(found("empty.jpg", b"").1, DateSource::Modified);
    assert_eq!(
        found("cut.jpg", b"\xff\xd8\xff\xe1\x12").1,
        DateSource::Modified
    );
}
