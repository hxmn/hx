//! How fast a device can be read.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::device::BLOCK;
use super::{PLACES, Progress, RawDevice, Step, TestError, bytes_per_second};

const MIB: usize = 1024 * 1024;
const READS_PER_PLACE: u64 = 16;
const TIME_PER_PLACE: Duration = Duration::from_millis(400);
const RANDOM_TIME: Duration = Duration::from_secs(3);
const RANDOM_READS: usize = 5000;
// Why this limit: docs/adrs/ADR-0016-disk-info-sources-root-and-tests.md
const FAILING_LIMIT: Duration = Duration::from_mins(2);

/// The result of a speed test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Speed {
    /// Bytes per second at places spread evenly over the device, from its
    /// start to its end. `None` where a read failed.
    pub places: Vec<Option<u64>>,
    /// Bytes per second over all places.
    pub average: u64,
    /// The time of small reads at random places; `None` when all failed.
    pub latency: Option<Latency>,
    /// Reads that failed.
    pub failed_reads: u64,
}

/// How long reads of 4 KiB take, one after the other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Latency {
    /// Half of the reads were faster.
    pub median: Duration,
    /// 99 of 100 reads were faster.
    pub slowest: Duration,
    /// Reads per second.
    pub rate: u64,
}

pub(crate) fn measure_speed(
    device: &mut RawDevice,
    report: &mut dyn FnMut(Progress),
) -> Result<Speed, TestError> {
    if device.size() < MIB as u64 {
        return Err(TestError::TooSmall);
    }
    let mut places = Vec::new();
    let mut failed_reads = 0;
    let mut last_error = None;
    let mut total = (0, Duration::ZERO);
    for place in 0..PLACES {
        if device.stuck_at().is_some() || device.failing() >= FAILING_LIMIT {
            places.push(None);
            continue;
        }
        let progress = Progress::new(Step::Speed, (place * 100 / PLACES) as u64);
        report(progress.clone());
        let mut on_silence = silence_report(report, progress);
        match read_place(device, place, &mut on_silence) {
            Ok((bytes, time)) => {
                places.push(Some(bytes_per_second(bytes, time.as_secs_f64())));
                total = (total.0 + bytes, total.1 + time);
            }
            Err(err) => {
                places.push(None);
                failed_reads += u64::from(device.stuck_at().is_none());
                last_error = Some(err);
            }
        }
    }
    if let Some(err) = last_error.filter(|_| total.0 == 0) {
        return Err(TestError::Read(err));
    }
    let (times, failed) = read_randomly(device, report);
    Ok(Speed {
        places,
        average: bytes_per_second(total.0, total.1.as_secs_f64()),
        latency: summarize(times),
        failed_reads: failed_reads + failed,
    })
}

fn silence_report(
    report: &mut dyn FnMut(Progress),
    progress: Progress,
) -> impl FnMut(u64) + use<'_> {
    move |seconds| {
        report(Progress {
            silence: Some(seconds),
            ..progress.clone()
        });
    }
}

fn read_place(
    device: &mut RawDevice,
    place: usize,
    on_silence: &mut dyn FnMut(u64),
) -> std::io::Result<(u64, Duration)> {
    let mib = MIB as u64;
    let last = (device.size() / mib).saturating_sub(READS_PER_PLACE);
    let first = last * place as u64 / (PLACES as u64 - 1);
    let start = Instant::now();
    let mut bytes = 0;
    for index in first..(first + READS_PER_PLACE).min(device.size() / mib) {
        device.read(index * mib, MIB, on_silence)?;
        bytes += mib;
        if start.elapsed() > TIME_PER_PLACE {
            break;
        }
    }
    Ok((bytes, start.elapsed()))
}

fn read_randomly(device: &mut RawDevice, report: &mut dyn FnMut(Progress)) -> (Vec<Duration>, u64) {
    let blocks = device.size() / BLOCK as u64;
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut times = Vec::new();
    let mut failed = 0;
    let start = Instant::now();
    let mut reported = 0;
    for _ in 0..RANDOM_READS {
        let elapsed = start.elapsed();
        if elapsed > RANDOM_TIME || device.stuck_at().is_some() {
            break;
        }
        let percent = elapsed.as_millis() * 100 / RANDOM_TIME.as_millis();
        if percent >= reported {
            let percent = u64::try_from(percent).unwrap_or(100);
            report(Progress::new(Step::Latency, percent));
            reported = u128::from(percent) + 5;
        }
        state = next_random(state);
        let mut on_silence = silence_report(report, Progress::new(Step::Latency, 100));
        match device.read(state % blocks * BLOCK as u64, BLOCK, &mut on_silence) {
            Ok(time) => times.push(time),
            Err(_) => failed += u64::from(device.stuck_at().is_none()),
        }
    }
    (times, failed)
}

fn next_random(state: u64) -> u64 {
    let state = state ^ (state << 13);
    let state = state ^ (state >> 7);
    state ^ (state << 17)
}

fn summarize(mut times: Vec<Duration>) -> Option<Latency> {
    times.sort_unstable();
    let total: Duration = times.iter().sum();
    Some(Latency {
        median: *times.get(times.len() / 2)?,
        slowest: *times.get(times.len() * 99 / 100)?,
        rate: bytes_per_second(times.len() as u64, total.as_secs_f64()),
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn latency_is_the_median_and_the_slow_end() {
        let times = (1..=100).rev().map(Duration::from_millis).collect();
        let latency = summarize(times).unwrap();
        assert_eq!(latency.median, Duration::from_millis(51));
        assert_eq!(latency.slowest, Duration::from_millis(100));
        assert_eq!(latency.rate, 19);
        assert_eq!(summarize(Vec::new()), None);
    }

    #[test]
    fn a_device_is_measured_from_its_start_to_its_end() {
        // Some file systems refuse O_DIRECT: docs/specs/SPEC-0008-disks.md
        let file = tempfile::NamedTempFile::new().unwrap();
        file.as_file().set_len(8 * MIB as u64 + 100).unwrap();
        let mut steps = Vec::new();
        let mut report = |progress: Progress| steps.push(progress.step);
        let mut device = match RawDevice::open(file.path(), 8 * MIB as u64 + 100) {
            Err(TestError::Open(err)) if err.kind() == std::io::ErrorKind::InvalidInput => return,
            result => result.unwrap(),
        };
        let speed = measure_speed(&mut device, &mut report).unwrap();
        assert_eq!(speed.places.len(), PLACES);
        assert!(speed.places.iter().all(Option::is_some));
        assert_eq!(speed.failed_reads, 0);
        assert!(speed.average > 0);
        assert!(speed.latency.is_some());
        assert!(steps.contains(&Step::Latency));
    }

    #[test]
    fn a_missing_device_is_an_error() {
        let result = RawDevice::open(Path::new("/nonexistent"), 1 << 30);
        assert!(matches!(result, Err(TestError::Open(_))));
    }

    #[test]
    fn a_device_that_stops_answering_keeps_the_places_before() {
        let half = 64 * MIB as u64;
        let open = move || {
            Ok(move |_: &mut [u8], offset| {
                if offset >= half {
                    std::thread::sleep(Duration::from_mins(1));
                }
                Ok(())
            })
        };
        let limit = Duration::from_secs(1);
        let mut device = RawDevice::start(2 * half, limit, open).unwrap();
        let speed = measure_speed(&mut device, &mut |_| {}).unwrap();
        assert_eq!(speed.places.len(), PLACES);
        assert!(speed.places[0].is_some() && speed.places[PLACES - 1].is_none());
        assert_eq!(speed.failed_reads, 0);
        assert_eq!(speed.latency, None);
        assert_eq!(device.stuck_at(), Some(half));
    }
}
