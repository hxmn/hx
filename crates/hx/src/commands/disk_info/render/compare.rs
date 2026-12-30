use hx_core::human::format_size;
use hx_disk_info::{DiskInfo, Drive, Finding, Verdict};

use super::drive::format_age;
use super::sheet::{Mark, Sheet};
use crate::ui::paint::Tone;

const HEADER: [&str; 5] = [
    "DRIVE",
    "SERIAL NUMBER",
    "HAS RUN FOR",
    "TEMPERATURE",
    "WRITTEN",
];

/// A row for each drive, to find the bad one and to pull out the right one.
pub fn add_drives(sheet: &mut Sheet, info: &DiskInfo, findings: &[Finding]) {
    let is_hardware = |it: &&Drive| !it.is_virtual && it.array_controller().is_none();
    let drives: Vec<&Drive> = info.drives.iter().filter(is_hardware).collect();
    if drives.len() < 2 {
        return;
    }
    let rows: Vec<[String; 5]> = drives.iter().map(|drive| cells(drive)).collect();
    let mut widths = HEADER.map(|title| title.chars().count());
    for row in &rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = cell.chars().count().max(*width);
        }
    }
    let join = |cells: &[String; 5]| {
        let cells = cells.iter().zip(widths);
        let cells: Vec<String> = cells
            .map(|(cell, width)| format!("{cell:<width$}"))
            .collect();
        cells.join("  ")
    };
    sheet.heading("Drives");
    let header = join(&HEADER.map(str::to_string));
    sheet.line(&sheet.paint(Tone::Dim, &format!("  {header}")));
    for (drive, row) in drives.iter().zip(&rows) {
        let mark = sheet.mark(Mark::of(drive_verdict(drive, findings)));
        sheet.line(&format!("{mark} {}", join(row)));
    }
}

fn drive_verdict(drive: &Drive, findings: &[Finding]) -> Verdict {
    let of_drive = findings.iter().filter(|it| it.subject == drive.id);
    let worst = of_drive.map(|finding| finding.verdict).max();
    let says_something = drive.smart.as_ref().is_some_and(|it| it.passed.is_some());
    let without = if says_something {
        Verdict::Good
    } else {
        Verdict::Unknown
    };
    worst.unwrap_or(without)
}

fn cells(drive: &Drive) -> [String; 5] {
    let smart = drive.smart.as_ref();
    let serial = smart.and_then(|smart| smart.serial.clone());
    let temperature = smart.and_then(|smart| smart.temperature);
    let hours = smart.and_then(|smart| smart.power_on_hours);
    let written = smart.and_then(|smart| smart.bytes_written);
    let known = |text: Option<String>| text.unwrap_or_else(|| "?".to_string());
    [
        drive.id.clone(),
        known(serial.or_else(|| drive.serial.clone())),
        known(hours.map(format_age)),
        known(
            temperature
                .or(drive.temperature)
                .map(|it| format!("{it} °C")),
        ),
        known(written.map(format_size)),
    ]
}
