use super::{Finding, Verdict};
use crate::model::{Drive, Medium};
use crate::smart::{Attribute, AttributeFailure, SelfTestEntry, Smart};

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

pub fn assess_drive(drive: &Drive, findings: &mut Vec<Finding>) {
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
