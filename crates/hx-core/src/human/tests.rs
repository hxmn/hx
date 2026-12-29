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
