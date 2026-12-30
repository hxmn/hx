//! The self-tests that run inside a drive.

use std::error::Error;
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{Progress, Step, TestLevel};
use crate::smart::{Address, Smart, SmartError, read_self_tests, start_self_test};

// Why these limits: docs/adrs/ADR-0016-disk-info-sources-root-and-tests.md
const SHORTEST_LIMIT: Duration = Duration::from_mins(15);
const LONGEST_LIMIT: Duration = Duration::from_hours(72);

/// How a self-test ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    /// The drive found nothing.
    Passed,
    /// The drive found something, in its words.
    Failed(String),
    /// There is no result, and why.
    NotRun(String),
}

/// A drive to test.
pub struct Candidate<'a> {
    /// Its id.
    pub id: String,
    /// How `smartctl` reaches it.
    pub address: Address,
    /// What is known about it, or why nothing is.
    pub smart: Result<&'a Smart, &'a str>,
}

/// Runs the self-test of all `drives` at once and waits for the last one.
pub fn run_self_tests(
    drives: &[Candidate],
    level: TestLevel,
    report: &mut dyn FnMut(Progress),
) -> Vec<(String, Outcome)> {
    let is_extended = level == TestLevel::Full;
    let pause = Duration::from_secs(if is_extended { 30 } else { 5 });
    let mut results = Vec::new();
    let mut running = Vec::new();
    for drive in drives {
        match start(drive, is_extended) {
            Ok(()) => running.push(drive),
            Err(reason) => results.push((drive.id.clone(), Outcome::NotRun(reason))),
        }
    }
    let begin = Instant::now();
    while !running.is_empty() {
        thread::sleep(pause);
        running.retain(|drive| match read_self_tests(&drive.address) {
            Ok(Smart {
                test_remaining: Some(left),
                ..
            }) => {
                let limit = time_limit(drive.smart.ok(), is_extended);
                if begin.elapsed() >= limit {
                    let minutes = limit.as_secs() / 60;
                    let reason = format!("it did not end in {minutes} minutes");
                    results.push((drive.id.clone(), Outcome::NotRun(reason)));
                    return false;
                }
                let step = Step::SelfTest(drive.id.clone());
                report(Progress::new(step, 100_u64.saturating_sub(left)));
                true
            }
            Ok(smart) => {
                results.push((drive.id.clone(), outcome(&smart)));
                false
            }
            Err(err) => {
                results.push((drive.id.clone(), Outcome::NotRun(describe(&err))));
                false
            }
        });
    }
    results
}

fn time_limit(smart: Option<&Smart>, is_extended: bool) -> Duration {
    let minutes = smart.and_then(|smart| smart.test_minutes);
    match minutes {
        Some((_, extended)) if is_extended => {
            Duration::from_mins(extended.saturating_mul(3)).clamp(SHORTEST_LIMIT, LONGEST_LIMIT)
        }
        None if is_extended => LONGEST_LIMIT,
        _ => SHORTEST_LIMIT,
    }
}

fn start(drive: &Candidate, is_extended: bool) -> Result<(), String> {
    let smart = drive.smart?;
    if smart.has_self_tests == Some(false) {
        return Err("the drive has no self-tests".to_string());
    }
    if smart.test_remaining.is_some() {
        return Err("another self-test is under way".to_string());
    }
    start_self_test(&drive.address, is_extended).map_err(|err| describe(&err))
}

fn describe(error: &SmartError) -> String {
    match error.source() {
        Some(source) => format!("{error}: {source}"),
        None => error.to_string(),
    }
}

fn outcome(smart: &Smart) -> Outcome {
    let Some(latest) = smart.self_tests.first() else {
        return Outcome::NotRun("the drive keeps no log of its self-tests".to_string());
    };
    match latest.passed {
        Some(true) => Outcome::Passed,
        Some(false) => Outcome::Failed(match latest.failed_block {
            Some(block) => format!("{}, at block {block}", latest.status),
            None => latest.status.clone(),
        }),
        None => Outcome::NotRun(latest.status.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smart::SelfTestEntry;

    #[test]
    fn only_a_finished_test_has_a_result() {
        let with = |passed, failed_block| Smart {
            self_tests: vec![SelfTestEntry {
                kind: "Short".into(),
                is_extended: false,
                status: "words".into(),
                passed,
                hours: None,
                failed_block,
            }],
            ..Smart::default()
        };
        assert_eq!(outcome(&with(Some(true), None)), Outcome::Passed);
        let failed = Outcome::Failed("words, at block 7".into());
        assert_eq!(outcome(&with(Some(false), Some(7))), failed);
        assert_eq!(outcome(&with(None, None)), Outcome::NotRun("words".into()));
        assert!(matches!(outcome(&Smart::default()), Outcome::NotRun(_)));
    }

    #[test]
    fn a_self_test_may_take_three_times_what_the_drive_says() {
        let smart = |minutes| Smart {
            test_minutes: Some(minutes),
            ..Smart::default()
        };
        let limit = |minutes, is_extended| time_limit(Some(&smart(minutes)), is_extended);
        assert_eq!(limit((2, 600), true), Duration::from_hours(30));
        assert_eq!(limit((2, 3), true), SHORTEST_LIMIT);
        assert_eq!(limit((2, 600), false), SHORTEST_LIMIT);
        assert_eq!(time_limit(None, true), LONGEST_LIMIT);
    }

    #[test]
    fn a_drive_that_cannot_test_itself_is_not_asked() {
        let without = Smart {
            has_self_tests: Some(false),
            ..Smart::default()
        };
        let busy = Smart {
            test_remaining: Some(50),
            ..Smart::default()
        };
        let candidate = |id: &str, smart| Candidate {
            id: id.to_string(),
            address: std::path::PathBuf::from("/nonexistent").into(),
            smart,
        };
        let drives = [
            candidate("a", Ok(&without)),
            candidate("b", Ok(&busy)),
            candidate("c", Err("no answer")),
        ];
        let results = run_self_tests(&drives, TestLevel::Lite, &mut |_| {});
        let not_run = |id: &str, reason: &str| (id.to_string(), Outcome::NotRun(reason.into()));
        assert_eq!(
            results,
            [
                not_run("a", "the drive has no self-tests"),
                not_run("b", "another self-test is under way"),
                not_run("c", "no answer"),
            ]
        );
    }
}
