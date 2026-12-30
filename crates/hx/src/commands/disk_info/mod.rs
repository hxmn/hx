//! `hx disk-info`: everything about a disk, and tests that only read
//! (ADR-0016).

mod choose;
mod render;
mod report;
pub mod root;

use std::ops::ControlFlow;
use std::path::PathBuf;
use std::process::ExitCode;

use hx_core::human::format_size;
use hx_disk_info::smart;
use hx_disk_info::testing::{Reading, Step};
use hx_disk_info::{
    DiskInfo, Drive, Inspection, Progress, Request, TestLevel, assess, list_drives, read_disk,
};

use crate::cli::{DiskInfoArgs, usage_error};
use crate::ui::mode::is_interactive;
use crate::ui::output::{Output, print_json};
use crate::ui::paint::Paint;
use choose::Choice;
use report::Report;
use root::Access;

#[cfg(test)]
pub use render::VERDICT_WORDS;
#[cfg(test)]
pub use report::DOCUMENTED_NAMES as REPORT_NAMES;

const LOCKED: &str = "this report is not complete, because sudo needs a password and there is no \
                      terminal to ask for it: run hx disk-info in a terminal to see the rest";

pub fn run(args: &DiskInfoArgs) -> anyhow::Result<ExitCode> {
    let paint = Paint::for_stdout(args.no_color);
    let device = match &args.device {
        Some(device) => device.clone(),
        None => match choose_device(paint, args.json)? {
            ControlFlow::Continue(device) => device,
            ControlFlow::Break(code) => return Ok(code),
        },
    };
    let mut info = read_disk(&device)?;
    let level = if args.allow_full_test {
        Some(TestLevel::Full)
    } else {
        args.allow_lite_test.then_some(TestLevel::Lite)
    };
    let request = Request::new(&info, level);
    let output = Output::new(args.json);
    let access = (!request.is_empty()).then(|| root::find_access(args.no_sudo));
    let inspection = match access {
        Some(access) => root::run_inspection(&request, access, output)?,
        None => Inspection::default(),
    };
    inspection.add_health(&mut info);

    let findings = assess(&info, &inspection);
    let notes = notes(&info, &inspection, access);
    if args.json {
        print_json(&Report::new(&info, &inspection, &findings, notes))?;
    } else {
        for line in render::page(&info, &inspection, &findings, paint, render::page_width()) {
            println!("{line}");
        }
        for note in notes {
            eprintln!("note: {note}");
        }
    }
    let has_failed = inspection
        .tests
        .is_some_and(|tests| tests.has_failed() || tests.is_empty());
    Ok(if has_failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

fn choose_device(paint: Paint, json: bool) -> anyhow::Result<ControlFlow<ExitCode, PathBuf>> {
    let drives = list_drives()?;
    if drives.is_empty() {
        anyhow::bail!("found no drive: name a device, such as hx disk-info /dev/sda");
    }
    if json || !is_interactive() {
        usage_error(&choose::refusal(&drives, json));
    }
    Ok(match choose::ask_drive(&drives, paint)? {
        Choice::Drive(path) => ControlFlow::Continue(path),
        Choice::Cancelled => {
            println!("No drive chosen.");
            ControlFlow::Break(ExitCode::SUCCESS)
        }
        Choice::Interrupted => ControlFlow::Break(ExitCode::from(130)),
    })
}

fn notes(info: &DiskInfo, inspection: &Inspection, access: Option<Access>) -> Vec<String> {
    let mut notes = Vec::new();
    let is_missed = info.drives.iter().any(Drive::supports_smart);
    if is_missed && !smart::is_installed() {
        let command = if cfg!(target_os = "macos") {
            "brew install smartmontools"
        } else {
            "install the package smartmontools"
        };
        notes.push(format!(
            "smartctl is missing, so little is known about the health of the drive: {command}"
        ));
    }
    let is_partial = inspection.smart.iter().any(|(_, smart)| smart.is_err())
        || inspection.physical.iter().any(|(_, it)| it.is_err())
        || inspection.volumes.iter().any(Result::is_err)
        || inspection.encrypted.iter().any(Result::is_err);
    if access == Some(Access::Locked) {
        notes.push(LOCKED.to_string());
        return notes;
    }
    if is_partial && access == Some(Access::Declined) {
        notes.push("more is known only to root: leave out --no-sudo to see it".to_string());
        return notes;
    }
    let smart = inspection.smart.iter().filter_map(|(id, smart)| {
        let error = smart.as_ref().err()?;
        Some(format!("no health data from {id}: {error}"))
    });
    let physical = inspection.physical.iter().filter_map(|(id, drives)| {
        let error = drives.as_ref().err()?;
        Some(format!("no health data from RAID controller {id}: {error}"))
    });
    notes.extend(smart.chain(physical).filter(|_| smart::is_installed()));
    let is_silent = |drive: &&Drive| drive.smart.as_ref().is_some_and(|it| it.passed.is_none());
    let silent = info.drives.iter().filter(is_silent);
    notes.extend(silent.map(|drive| {
        let id = &drive.id;
        format!("{id} does not say whether it is healthy; some RAID controllers hide that")
    }));
    let volumes = inspection.volumes.iter().filter_map(|it| it.as_ref().err());
    let encrypted = inspection
        .encrypted
        .iter()
        .filter_map(|it| it.as_ref().err());
    notes.extend(volumes.chain(encrypted).cloned());
    notes
}

fn progress_message(progress: &Progress) -> String {
    if let Some(reading) = &progress.reading {
        return reading_message(progress, reading);
    }
    let what = match &progress.step {
        Step::Speed => "Measuring the read speed".to_string(),
        Step::Latency => "Measuring small reads".to_string(),
        Step::Surface => "Reading every byte".to_string(),
        Step::SelfTest(id) => format!("{id} is testing itself"),
    };
    let silence_text = |seconds| format!(", no answer for {seconds} s");
    let silence = progress.silence.map_or_default(silence_text);
    format!("{what}, {}% done{silence}…", progress.percent)
}

fn reading_message(progress: &Progress, reading: &Reading) -> String {
    let mut parts = vec![format!(
        "Reading every byte, {}%: {} of {}",
        progress.percent,
        format_size(reading.done),
        format_size(reading.total)
    )];
    if reading.bad_blocks > 0 {
        parts.push(format!("unreadable blocks: {}", reading.bad_blocks));
    }
    if let Some(seconds) = progress.silence {
        parts.push(format!("no answer for {seconds} s"));
    } else if let Some(rate) = reading.rate.filter(|rate| *rate > 0) {
        let left = reading.total.saturating_sub(reading.done) / rate;
        parts.push(format!("{}/s", format_size(rate)));
        parts.push(format!("{} left", format_wait(left)));
    }
    parts.join(", ")
}

fn format_wait(seconds: u64) -> String {
    match seconds.div_ceil(60) {
        minutes @ 0..120 => format!("{minutes} min"),
        minutes => format!("{} h", (minutes + 30) / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_of_every_byte_shows_that_it_moves_or_that_it_waits() {
        let mut progress = Progress {
            step: Step::Surface,
            percent: 0,
            reading: Some(Reading {
                done: 400 << 20,
                total: 117 << 30,
                rate: Some(20 << 20),
                bad_blocks: 0,
            }),
            silence: None,
        };
        let expected = "Reading every byte, 0%: 400.0 MiB of 117.0 GiB, 20.0 MiB/s, 100 min left";
        assert_eq!(progress_message(&progress), expected);
        progress.silence = Some(12);
        let expected = "Reading every byte, 0%: 400.0 MiB of 117.0 GiB, no answer for 12 s";
        assert_eq!(progress_message(&progress), expected);
        progress.step = Step::Speed;
        progress.reading = None;
        let expected = "Measuring the read speed, 0% done, no answer for 12 s…";
        assert_eq!(progress_message(&progress), expected);
    }

    #[test]
    fn a_report_without_the_password_says_that_it_is_not_complete() {
        let of = |access| notes(&DiskInfo::default(), &Inspection::default(), access);
        assert_eq!(of(Some(Access::Locked)), [LOCKED]);
        for access in [None, Some(Access::Root), Some(Access::Sudo)] {
            assert_eq!(of(access), [""; 0]);
        }
        assert_eq!(of(Some(Access::Declined)), [""; 0]);
        let partial = Inspection {
            smart: vec![("sda".into(), Err("no permission".into()))],
            ..Inspection::default()
        };
        let notes = notes(&DiskInfo::default(), &partial, Some(Access::Declined));
        assert!(notes[0].contains("leave out --no-sudo"), "{notes:?}");
    }

    #[test]
    fn a_long_wait_is_told_in_hours() {
        assert_eq!(format_wait(10), "1 min");
        assert_eq!(format_wait(7140), "119 min");
        assert_eq!(format_wait(3 * 3600), "3 h");
    }
}
