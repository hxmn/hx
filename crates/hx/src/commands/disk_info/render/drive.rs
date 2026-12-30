use hx_core::human::format_size;
use hx_disk_info::smart::{Attribute, SelfTestEntry, Smart};
use hx_disk_info::verdict::{attribute_verdict, percent, temperature_verdict};
use hx_disk_info::{Drive, Medium, RaidRole, Verdict};

use super::fill_tone;
use super::sheet::{Mark, Sheet};
use crate::ui::paint::Tone;

const LISTED_TESTS: usize = 5;
const HOURS_PER_DAY: u64 = 24;
const HOURS_PER_YEAR: u64 = 8766;
const DECIMAL_UNITS: [(&str, u64); 3] = [
    ("TB", 1_000_000_000_000),
    ("GB", 1_000_000_000),
    ("MB", 1_000_000),
];

/// What the drive is.
pub fn add_drive(sheet: &mut Sheet, drive: &Drive) {
    let none = Smart::default();
    let smart = drive.smart.as_ref().unwrap_or(&none);
    sheet.heading(&format!("Drive {}", drive.id));
    sheet.known_field("Model", smart.model.as_ref().or(drive.model.as_ref()));
    sheet.known_field("Family", smart.family.as_ref());
    sheet.field("Kind", &describe_kind(drive, smart));
    let place = drive.raid.map(|role| match role {
        RaidRole::Array(id) => format!("made by RAID controller {id} out of drives behind it"),
        RaidRole::Physical(id) => format!("behind RAID controller {id}"),
    });
    sheet.known_field("Place", place);
    sheet.known_field("Capacity", drive.size.map(format_capacity));
    let standard = smart.standard.as_ref();
    let connection = drive.connection.as_ref().or(smart.connection.as_ref());
    let connection = [drive.bus.as_ref(), connection, standard];
    let connection: Vec<&str> = connection
        .into_iter()
        .flatten()
        .map(String::as_str)
        .collect();
    let is_known = !connection.is_empty();
    sheet.known_field("Connection", is_known.then(|| connection.join(", ")));
    sheet.known_field("Form factor", smart.form_factor.as_ref());
    sheet.known_field(
        "Serial number",
        smart.serial.as_ref().or(drive.serial.as_ref()),
    );
    sheet.known_field(
        "Firmware",
        smart.firmware.as_ref().or(drive.firmware.as_ref()),
    );
    sheet.known_field("WWN", drive.wwn.as_ref());
    let sectors = drive
        .logical_sector
        .map(|logical| match drive.physical_sector {
            Some(physical) => format!("{logical} B logical, {physical} B physical"),
            None => format!("{logical} B"),
        });
    sheet.known_field("Sectors", sectors);
    sheet.known_field("Partition table", drive.partition_table.as_ref());
    sheet.known_field(
        "TRIM",
        drive.trim.map(|trim| if trim { "yes" } else { "no" }),
    );
    sheet.known_field("Write cache", drive.write_cache.as_ref());
    sheet.known_field("I/O scheduler", drive.scheduler.as_ref());
    if let Some(activity) = &drive.activity {
        let text = format!(
            "{} read, {} written, busy for {} s",
            format_size(activity.read),
            format_size(activity.written),
            activity.busy_millis / 1000
        );
        sheet.field("Since boot", &text);
    }
}

/// What the drive stores data on, in a word.
pub fn medium_name(drive: &Drive) -> &'static str {
    match drive.medium {
        _ if drive.is_virtual => "virtual drive",
        _ if drive.array_controller().is_some() => "RAID array",
        Some(Medium::Hdd) => "HDD",
        Some(Medium::Ssd) => "SSD",
        Some(Medium::Flash) => "flash memory",
        Some(Medium::SdCard) => "SD card",
        None => "unknown",
    }
}

fn describe_kind(drive: &Drive, smart: &Smart) -> String {
    let kind = medium_name(drive);
    let rotation = smart.rotation_rpm.or(drive.rotation_rpm);
    let rotation = rotation.filter(|rpm| *rpm > 0);
    let rotation = rotation.map(|rpm| format!(", {rpm} rotations per minute"));
    let removable = if drive.removable { ", removable" } else { "" };
    format!("{kind}{}{removable}", rotation.unwrap_or_default())
}

/// `2.0 TB (1.8 TiB)`: as on the label, and as the system counts.
pub fn format_capacity(bytes: u64) -> String {
    let unit = DECIMAL_UNITS.iter().find(|(_, size)| bytes >= *size);
    match unit {
        Some((unit, size)) => {
            let tenths = (u128::from(bytes) * 10 + u128::from(*size) / 2) / u128::from(*size);
            format!(
                "{}.{} {unit} ({})",
                tenths / 10,
                tenths % 10,
                format_size(bytes)
            )
        }
        None => format_size(bytes),
    }
}

/// `200 days`, or `9.6 years` from the first year on.
pub fn format_age(hours: u64) -> String {
    if hours < HOURS_PER_YEAR {
        return format!("{} days", hours / HOURS_PER_DAY);
    }
    let tenths = (hours * 10 + HOURS_PER_YEAR / 2) / HOURS_PER_YEAR;
    format!("{}.{} years", tenths / 10, tenths % 10)
}

/// How the drive is doing.
pub fn add_health(sheet: &mut Sheet, drive: &Drive) {
    let smart = drive.smart.as_ref();
    let temperature = smart.and_then(|smart| smart.temperature);
    let temperature = temperature.or(drive.temperature);
    if smart.is_none() && temperature.is_none() {
        return;
    }
    sheet.heading(&format!("Health of {}", drive.id));
    let (mark, words) = match smart.and_then(|smart| smart.passed) {
        Some(true) => (Mark::Good, "the drive calls itself healthy"),
        Some(false) => (Mark::Bad, "the drive expects to fail"),
        None => (Mark::Unknown, "the drive does not say"),
    };
    let mark = sheet.mark(mark);
    sheet.field("Self-assessment", &format!("{mark} {words}"));
    add_temperature(sheet, drive, temperature);
    if let Some(smart) = smart {
        add_wear(sheet, smart);
        add_counts(sheet, smart);
        add_attributes(sheet, &smart.attributes);
        add_self_tests(sheet, smart);
    }
}

fn add_temperature(sheet: &mut Sheet, drive: &Drive, temperature: Option<i64>) {
    let Some(temperature) = temperature else {
        return;
    };
    let smart = drive.smart.as_ref();
    let Some(limit) = smart.and_then(|smart| smart.temperature_limit) else {
        sheet.field("Temperature", &format!("{temperature} °C"));
        return;
    };
    let tone = match temperature_verdict(temperature, Some(limit), drive.medium) {
        _ if temperature >= limit => Tone::Bad,
        Verdict::Good => Tone::Good,
        _ => Tone::Attention,
    };
    let part = u64::try_from(temperature).unwrap_or(0);
    let share = percent(part, u64::try_from(limit).unwrap_or(1));
    let text = format!("{temperature} °C, the limit is {limit} °C");
    sheet.meter("Temperature", share, tone, &text);
    let highest = smart.and_then(|smart| smart.temperature_highest);
    sheet.known_field(
        "Hottest so far",
        highest.map(|highest| format!("{highest} °C")),
    );
}

fn add_wear(sheet: &mut Sheet, smart: &Smart) {
    if let Some(wear) = smart.wear_percent {
        let text = format!("{wear:>3}%  of its rated endurance is used");
        sheet.meter("Wear", wear, fill_tone(wear), &text);
    }
    if let Some(spare) = smart.spare_percent {
        let limit = smart.spare_threshold.unwrap_or(0);
        let tone = if spare < limit {
            Tone::Bad
        } else if spare < 50 {
            Tone::Attention
        } else {
            Tone::Good
        };
        let text = format!("{spare:>3}%  are left, the limit is {limit}%");
        sheet.meter("Spare blocks", spare, tone, &text);
    }
}

fn add_counts(sheet: &mut Sheet, smart: &Smart) {
    if let Some(hours) = smart.power_on_hours {
        let age = format_age(hours);
        let cycles = smart.power_cycles;
        let cycles = cycles.map(|count| format!(", power cycles: {count}"));
        let text = format!("{age} ({hours} hours){}", cycles.unwrap_or_default());
        sheet.field("Has run for", &text);
    }
    sheet.known_field("Written", smart.bytes_written.map(format_size));
    sheet.known_field("Read", smart.bytes_read.map(format_size));
    let count = |count: Option<u64>| count.map(|count| count.to_string());
    sheet.known_field("Power losses", count(smart.unsafe_shutdowns));
    sheet.known_field("Media errors", count(smart.media_errors));
    sheet.known_field("Grown defects", count(smart.grown_defects));
}

fn add_attributes(sheet: &mut Sheet, attributes: &[Attribute]) {
    if attributes.is_empty() {
        return;
    }
    sheet.blank();
    let header = format!("   ID  {:<26}  VALUE  WORST  LIMIT  RAW", "ATTRIBUTE");
    sheet.line(&sheet.paint(Tone::Dim, &header));
    for attribute in attributes {
        let mark = Mark::of(attribute_verdict(attribute));
        let Attribute {
            id,
            value,
            worst,
            threshold,
            raw_text,
            ..
        } = attribute;
        let name = attribute.name.replace('_', " ");
        let mark = sheet.mark(mark);
        sheet.line(&format!(
            "{mark} {id:>3}  {name:<26}  {value:>5}  {worst:>5}  {threshold:>5}  {raw_text}"
        ));
    }
}

fn add_self_tests(sheet: &mut Sheet, smart: &Smart) {
    if smart.self_tests.is_empty() {
        return;
    }
    let tests = smart.self_tests.iter().take(LISTED_TESTS);
    let times: Vec<String> = tests.clone().map(|test| time_text(test, smart)).collect();
    let width = times.iter().map(|time| time.chars().count()).max();
    let width = width.unwrap_or(0);
    sheet.blank();
    sheet.line(&sheet.paint(Tone::Dim, "LATEST SELF-TESTS"));
    for (test, time) in tests.zip(&times) {
        let mark = sheet.mark(match test.passed {
            Some(true) => Mark::Good,
            Some(false) => Mark::Bad,
            None => Mark::Unknown,
        });
        sheet.line(&format!(
            "{mark} {:<18}  {time:<width$}  {}",
            test.kind, test.status
        ));
    }
}

fn time_text(test: &SelfTestEntry, smart: &Smart) -> String {
    let Some(hours) = test.hours else {
        return String::new();
    };
    let since = smart.power_on_hours.and_then(|now| now.checked_sub(hours));
    match since {
        Some(since) => format!("at {hours} h, {} of use ago", format_age(since)),
        None => format!("at {hours} h"),
    }
}
