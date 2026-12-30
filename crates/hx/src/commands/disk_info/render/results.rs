use std::time::Duration;

use hx_core::human::format_size;
use hx_disk_info::inspect::TestResults;
use hx_disk_info::testing::self_test::Outcome;
use hx_disk_info::testing::speed::Speed;
use hx_disk_info::testing::surface::Surface;

use super::sheet::{Mark, Sheet};

const LISTED_BLOCKS: usize = 5;

/// What the tests have found.
pub fn add_results(sheet: &mut Sheet, tests: &TestResults) {
    sheet.heading("Tests");
    for (id, outcome) in &tests.self_tests {
        let (mark, text) = match outcome {
            Outcome::Passed => (Mark::Good, "passed".to_string()),
            Outcome::Failed(text) => (Mark::Bad, format!("failed: {text}")),
            Outcome::NotRun(reason) => (Mark::Unknown, format!("no result: {reason}")),
        };
        add_result(sheet, &format!("Self-test {id}"), mark, &text);
    }
    match &tests.surface {
        Some(Ok(surface)) => add_surface(sheet, surface),
        Some(Err(reason)) => add_missing(sheet, "Surface", reason),
        None => {}
    }
    if tests.surface.is_some() {
        sheet.blank();
    }
    match &tests.speed {
        Ok(speed) => add_speed(sheet, speed),
        Err(reason) => add_missing(sheet, "Read speed", reason),
    }
}

fn add_result(sheet: &mut Sheet, name: &str, mark: Mark, text: &str) {
    let mark = sheet.mark(mark);
    sheet.field(name, &format!("{mark} {text}"));
}

fn add_missing(sheet: &mut Sheet, name: &str, reason: &str) {
    add_result(sheet, name, Mark::Unknown, &format!("no result: {reason}"));
}

fn add_surface(sheet: &mut Sheet, surface: &Surface) {
    let checked = format_size(surface.checked);
    if surface.bad_blocks.is_empty() && surface.stopped {
        let text = format!("only {checked} could be read, then the test ended early");
        add_result(sheet, "Surface", Mark::Bad, &text);
    } else if surface.bad_blocks.is_empty() {
        let text = format!("all {checked} can be read");
        add_result(sheet, "Surface", Mark::Good, &text);
    } else {
        let count = surface.bad_blocks.len();
        let end = if surface.stopped {
            "; the test ended early"
        } else {
            ""
        };
        let text = format!("4 KiB blocks in {checked} that cannot be read: {count}{end}");
        add_result(sheet, "Surface", Mark::Bad, &text);
        let blocks = surface.bad_blocks.iter().take(LISTED_BLOCKS);
        let blocks: Vec<String> = blocks.map(ToString::to_string).collect();
        sheet.field("First at byte", &blocks.join(", "));
    }
    add_chart(sheet, &surface.places);
}

fn add_speed(sheet: &mut Sheet, speed: &Speed) {
    let mark = if speed.failed_reads == 0 {
        Mark::Good
    } else {
        Mark::Bad
    };
    let failed = match speed.failed_reads {
        0 => String::new(),
        count => format!(", failed reads: {count}"),
    };
    let text = format!("{} on average{failed}", format_speed(speed.average));
    add_result(sheet, "Read speed", mark, &text);
    if let Some(latency) = &speed.latency {
        let text = format!(
            "{} each, the slowest 1% over {}; {} per second",
            format_time(latency.median),
            format_time(latency.slowest),
            latency.rate
        );
        sheet.field("Small reads", &text);
    }
    add_chart(sheet, &speed.places);
}

fn add_chart(sheet: &mut Sheet, places: &[Option<u64>]) {
    if let Some(fastest) = places.iter().flatten().max() {
        sheet.blank();
        let ends = ("start of the device", "end");
        sheet.chart(places, &format_speed(*fastest), ends);
    }
}

fn format_speed(bytes_per_second: u64) -> String {
    format!("{}/s", format_size(bytes_per_second))
}

fn format_time(time: Duration) -> String {
    format!("{:.2} ms", time.as_secs_f64() * 1000.0)
}
