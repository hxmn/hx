//! Judging a disk from everything that is known about it.

mod drive;

use crate::inspect::Inspection;
use crate::model::{DiskInfo, Layer};
use crate::smart::Smart;
use crate::testing::self_test::Outcome;
use drive::assess_drive;
pub use drive::{attribute_verdict, temperature_verdict};

const FULL_PERCENT: u64 = 95;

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
        assess_drive(drive, &mut findings);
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
