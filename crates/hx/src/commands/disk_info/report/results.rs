use std::time::Duration;

use hx_disk_info::TestLevel;
use hx_disk_info::inspect::TestResults;
use hx_disk_info::testing::self_test::Outcome;
use hx_disk_info::testing::speed::Speed;
use hx_disk_info::testing::surface::Surface;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct TestsEntry {
    pub level: &'static str,
    pub speed: SpeedEntry,
    pub self_tests: Vec<OutcomeEntry>,
    pub surface: Option<SurfaceEntry>,
    pub stuck_at: Option<u64>,
}

#[derive(Debug, Default, Serialize)]
pub struct SpeedEntry {
    pub result: &'static str,
    pub reason: Option<String>,
    pub average: Option<u64>,
    pub places: Vec<Option<u64>>,
    pub failed_reads: Option<u64>,
    pub latency_median_micros: Option<u64>,
    pub latency_p99_micros: Option<u64>,
    pub random_reads_per_second: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct OutcomeEntry {
    pub drive: String,
    pub result: &'static str,
    pub reason: Option<String>,
}

#[derive(Debug, Default, Serialize)]
pub struct SurfaceEntry {
    pub result: &'static str,
    pub reason: Option<String>,
    pub bytes_checked: Option<u64>,
    pub places: Vec<Option<u64>>,
    pub bad_blocks: Vec<u64>,
    pub stopped_early: bool,
}

impl TestsEntry {
    pub fn new(tests: &TestResults) -> Self {
        Self {
            level: match tests.level {
                TestLevel::Lite => "lite",
                TestLevel::Full => "full",
            },
            speed: speed_entry(&tests.speed),
            self_tests: tests.self_tests.iter().map(outcome_entry).collect(),
            surface: tests.surface.as_ref().map(surface_entry),
            stuck_at: tests.stuck_at,
        }
    }
}

/// The word for how a test ended; `None` stands for a test without a result.
pub fn result_name(passed: Option<bool>) -> &'static str {
    match passed {
        Some(true) => "passed",
        Some(false) => "failed",
        None => "not_run",
    }
}

fn speed_entry(speed: &Result<Speed, String>) -> SpeedEntry {
    let speed = match speed {
        Ok(speed) => speed,
        Err(reason) => {
            return SpeedEntry {
                result: result_name(None),
                reason: Some(reason.clone()),
                ..SpeedEntry::default()
            };
        }
    };
    let latency = speed.latency.as_ref();
    SpeedEntry {
        result: result_name(Some(speed.failed_reads == 0)),
        reason: None,
        average: Some(speed.average),
        places: speed.places.clone(),
        failed_reads: Some(speed.failed_reads),
        latency_median_micros: latency.map(|latency| micros(latency.median)),
        latency_p99_micros: latency.map(|latency| micros(latency.slowest)),
        random_reads_per_second: latency.map(|latency| latency.rate),
    }
}

fn outcome_entry((drive, outcome): &(String, Outcome)) -> OutcomeEntry {
    let (passed, reason) = match outcome {
        Outcome::Passed => (Some(true), None),
        Outcome::Failed(reason) => (Some(false), Some(reason.clone())),
        Outcome::NotRun(reason) => (None, Some(reason.clone())),
    };
    OutcomeEntry {
        drive: drive.clone(),
        result: result_name(passed),
        reason,
    }
}

fn surface_entry(surface: &Result<Surface, String>) -> SurfaceEntry {
    match surface {
        Ok(surface) => SurfaceEntry {
            result: result_name(Some(!surface.has_failed())),
            reason: None,
            bytes_checked: Some(surface.checked),
            places: surface.places.clone(),
            bad_blocks: surface.bad_blocks.clone(),
            stopped_early: surface.stopped,
        },
        Err(reason) => SurfaceEntry {
            result: result_name(None),
            reason: Some(reason.clone()),
            ..SurfaceEntry::default()
        },
    }
}

fn micros(time: Duration) -> u64 {
    u64::try_from(time.as_micros()).unwrap_or(u64::MAX)
}
