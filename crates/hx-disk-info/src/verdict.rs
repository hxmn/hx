//! Judging a disk from everything that is known about it.

use crate::inspect::Inspection;
use crate::model::{DiskInfo, Layer, Medium};
use crate::smart::{Attribute, AttributeFailure, SelfTestEntry, Smart};
use crate::testing::self_test::Outcome;

const FULL_PERCENT: u64 = 95;
const WORN_PERCENT: u64 = 90;
const HOT_HDD: i64 = 60;
const HOT_SSD: i64 = 75;

// Raw counts that are 0 on a sound drive: docs/specs/SPEC-0008-disks.md
const BAD_COUNTS: &[(u64, &str)] = &[
    (5, "bad sectors that were replaced"),
    (187, "errors that could not be corrected"),
    (197, "sectors that wait to be replaced"),
    (198, "sectors that cannot be read"),
];

const NVME_WARNINGS: &[&str] = &[
    "the spare blocks run out",
    "the drive is too hot or too cold",
    "the drive has become unreliable",
    "the drive is read-only now",
    "the backup of its cache has failed",
    "its persistent memory has failed",
];

/// How a disk is doing. The later, the worse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    /// No drive says anything, and nothing is wrong otherwise.
    Unknown,
    /// Nothing is wrong.
    Good,
    /// Something needs a look.
    Attention,
    /// Data is in danger.
    Failing,
}

/// One reason for a verdict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// What it means for the disk.
    pub verdict: Verdict,
    /// The name of the layer or the id of the drive it is about.
    pub subject: String,
    /// What was found.
    pub text: String,
}

/// The worst of the `findings`; good or unknown when there are none.
#[must_use]
pub fn verdict(info: &DiskInfo, findings: &[Finding]) -> Verdict {
    let says_something =
        |smart: &Option<Smart>| smart.as_ref().is_some_and(|smart| smart.passed.is_some());
    let is_known =
        !info.drives.is_empty() && info.drives.iter().all(|drive| says_something(&drive.smart));
    let without = if is_known {
        Verdict::Good
    } else {
        Verdict::Unknown
    };
    let worst = findings.iter().map(|finding| finding.verdict).max();
    worst.unwrap_or(without)
}

/// Everything that is wrong, the worst first.
#[must_use]
pub fn assess(info: &DiskInfo, inspection: &Inspection) -> Vec<Finding> {
    let mut findings = Vec::new();
    for layer in &info.layers {
        assess_layer(layer, &mut findings);
    }
    for drive in &info.drives {
        let mut add = |verdict, text: String| {
            findings.push(Finding {
                verdict,
                subject: drive.id.clone(),
                text,
            });
        };
        if let Some(smart) = &drive.smart {
            assess_smart(smart, &mut add);
        }
        assess_temperature(
            drive.temperature,
            drive.medium,
            drive.smart.as_ref(),
            &mut add,
        );
    }
    assess_tests(info, inspection, &mut findings);
    findings.sort_by_key(|finding| std::cmp::Reverse(finding.verdict));
    findings
}

fn assess_layer(layer: &Layer, findings: &mut Vec<Finding>) {
    let mut add = |verdict, text: String| {
        findings.push(Finding {
            verdict,
            subject: layer.name.clone(),
            text,
        });
    };
    if layer.degraded {
        add(
            Verdict::Attention,
            "the array has lost a drive and is less safe now".to_string(),
        );
    }
    let errors = layer.filesystem.as_ref().and_then(|fs| fs.errors);
    if let Some(errors) = errors.filter(|errors| *errors > 0) {
        add(
            Verdict::Attention,
            format!("the file system needs a check with fsck, errors on record: {errors}"),
        );
    }
    let space = layer.mounts.iter().find_map(|mount| mount.space);
    if let Some(space) = space.filter(|_| !layer.read_only) {
        let writable = space.used.saturating_add(space.available);
        let used = percent(space.used, writable);
        if used >= FULL_PERCENT {
            add(
                Verdict::Attention,
                format!("the file system is {used}% full"),
            );
        }
    }
}

fn assess_smart(smart: &Smart, add: &mut impl FnMut(Verdict, String)) {
    if smart.passed == Some(false) {
        let text = "the drive expects to fail soon: back up its data now";
        add(Verdict::Failing, text.to_string());
    }
    for (bit, text) in NVME_WARNINGS.iter().enumerate() {
        if smart.critical_warning >> bit & 1 == 1 {
            add(Verdict::Failing, (*text).to_string());
        }
    }
    for attribute in &smart.attributes {
        assess_attribute(attribute, add);
    }
    if let Some(errors) = smart.media_errors.filter(|count| *count > 0) {
        add(
            Verdict::Attention,
            format!("data that could not be read or written correctly: {errors} times"),
        );
    }
    if let Some(defects) = smart.grown_defects.filter(|count| *count > 0) {
        add(
            Verdict::Attention,
            format!("sectors that went bad since the drive was made: {defects}"),
        );
    }
    if let Some(wear) = smart.wear_percent.filter(|wear| *wear >= WORN_PERCENT) {
        add(
            Verdict::Attention,
            format!("{wear}% of its rated endurance is used"),
        );
    }
    if let Some((spare, threshold)) = smart.spare_percent.zip(smart.spare_threshold)
        && spare < threshold
        && smart.critical_warning & 1 == 0
    {
        add(
            Verdict::Failing,
            format!("only {spare}% of its spare blocks are left"),
        );
    }
    let latest = smart.self_tests.iter().find(|test| test.passed.is_some());
    let mut extended = smart.self_tests.iter().filter(|test| test.is_extended);
    let extended = extended.find(|test| test.passed.is_some());
    let failed = [latest, extended].into_iter().flatten();
    if let Some(test) = failed
        .filter(|test| test.passed == Some(false))
        .max_by_key(|test| test.is_extended)
    {
        add(Verdict::Failing, describe_failure(test));
    }
}

/// What one attribute means for the drive.
#[must_use]
pub fn attribute_verdict(attribute: &Attribute) -> Verdict {
    match attribute.failed {
        AttributeFailure::Now => Verdict::Failing,
        AttributeFailure::Past => Verdict::Attention,
        AttributeFailure::Never if bad_count(attribute).is_some() => Verdict::Attention,
        AttributeFailure::Never => Verdict::Good,
    }
}

fn bad_count(attribute: &Attribute) -> Option<&'static str> {
    let known = BAD_COUNTS.iter().find(|(id, _)| *id == attribute.id);
    known.filter(|_| attribute.raw > 0).map(|(_, text)| *text)
}

fn assess_attribute(attribute: &Attribute, add: &mut impl FnMut(Verdict, String)) {
    let name = attribute.name.replace('_', " ");
    match attribute.failed {
        AttributeFailure::Now => {
            let text = format!("{name} has reached the value at which the drive fails");
            add(Verdict::Failing, text);
        }
        AttributeFailure::Past => {
            let text = format!("{name} has been at the value at which the drive fails");
            add(Verdict::Attention, text);
        }
        AttributeFailure::Never => {}
    }
    if let Some(text) = bad_count(attribute) {
        add(
            Verdict::Attention,
            format!("{text}: {}", attribute.raw_text),
        );
    }
}

fn describe_failure(test: &SelfTestEntry) -> String {
    let when = test.hours.map(|hours| format!(" at {hours} hours"));
    let when = when.unwrap_or_default();
    format!("the self-test{when} failed: {}", test.status)
}

fn assess_temperature(
    sensor: Option<i64>,
    medium: Option<Medium>,
    smart: Option<&Smart>,
    add: &mut impl FnMut(Verdict, String),
) {
    let Some(temperature) = smart.and_then(|smart| smart.temperature).or(sensor) else {
        return;
    };
    let usual = match medium {
        Some(Medium::Hdd) => HOT_HDD,
        _ => HOT_SSD,
    };
    let limit = smart.and_then(|smart| smart.temperature_limit);
    if temperature >= limit.unwrap_or(usual) {
        add(Verdict::Attention, format!("it is hot: {temperature} °C"));
    }
}

fn assess_tests(info: &DiskInfo, inspection: &Inspection, findings: &mut Vec<Finding>) {
    let Some(tests) = &inspection.tests else {
        return;
    };
    let selected = info.selected_layer().map(|layer| layer.name.clone());
    let selected = selected.unwrap_or_default();
    let mut add = |subject: &str, text: String| {
        findings.push(Finding {
            verdict: Verdict::Failing,
            subject: subject.to_string(),
            text,
        });
    };
    if let Ok(speed) = &tests.speed
        && speed.failed_reads > 0
    {
        add(
            &selected,
            format!("test reads that failed: {}", speed.failed_reads),
        );
    }
    if let Some(Ok(surface)) = &tests.surface
        && !surface.bad_blocks.is_empty()
    {
        let count = surface.bad_blocks.len();
        add(&selected, format!("blocks that cannot be read: {count}"));
    }
    for (id, outcome) in &tests.self_tests {
        let in_log = findings_in_log(info, id);
        if let Outcome::Failed(text) = outcome
            && !in_log
        {
            add(id, format!("the self-test failed: {text}"));
        }
    }
}

fn findings_in_log(info: &DiskInfo, id: &str) -> bool {
    let drive = info.drives.iter().find(|drive| drive.id == id);
    let smart = drive.and_then(|drive| drive.smart.as_ref());
    let latest = smart.and_then(|smart| smart.self_tests.first());
    latest.is_some_and(|test| test.passed == Some(false))
}

/// How many percent of `total` are `part`, rounded up; 0 of nothing.
#[must_use]
pub fn percent(part: u64, total: u64) -> u64 {
    let share = (u128::from(part) * 100).div_ceil(u128::from(total.max(1)));
    u64::try_from(share).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests;
