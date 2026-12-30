//! `hx disk-info`: everything about a disk, and tests that only read
//! (ADR-0016).

mod choose;
mod render;
mod report;
pub mod root;

use std::ops::ControlFlow;
use std::path::PathBuf;
use std::process::ExitCode;

use hx_disk_info::inspect;
use hx_disk_info::smart;
use hx_disk_info::testing::Step;
use hx_disk_info::{
    DiskInfo, Drive, Inspection, Progress, Request, TestLevel, assess, list_drives, read_disk,
};

use crate::cli::{DiskInfoArgs, usage_error};
use crate::ui::mode::is_interactive;
use crate::ui::output::{Output, print_json};
use crate::ui::paint::Paint;
use choose::Choice;
use report::Report;

#[cfg(test)]
pub use render::VERDICT_WORDS;
#[cfg(test)]
pub use report::DOCUMENTED_NAMES as REPORT_NAMES;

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
    let inspection = if request.is_empty() {
        Inspection::default()
    } else {
        root::run_inspection(&request, args.no_sudo, output)?
    };
    inspection.add_health(&mut info);

    let findings = assess(&info, &inspection);
    let notes = notes(&info, &inspection, args.no_sudo);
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

fn notes(info: &DiskInfo, inspection: &Inspection, no_sudo: bool) -> Vec<String> {
    let mut notes = Vec::new();
    let is_hardware = info.drives.iter().any(|drive| !drive.is_virtual);
    if is_hardware && !smart::is_installed() {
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
    if is_partial && no_sudo && !inspect::is_root() {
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
    let what = match &progress.step {
        Step::Speed => "Measuring the read speed".to_string(),
        Step::Latency => "Measuring small reads".to_string(),
        Step::Surface => "Reading every byte".to_string(),
        Step::SelfTest(id) => format!("{id} is testing itself"),
    };
    format!("{what}, {}% done…", progress.percent)
}
