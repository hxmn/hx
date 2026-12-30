//! Reading every byte of a device.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::device::BLOCK;
use super::{PLACES, Progress, RawDevice, Reading, Step, TestError, bytes_per_second};

const CHUNK: usize = 4 * 1024 * 1024;
const MAX_BAD_BLOCKS: usize = 100;
// Why these limits: docs/adrs/ADR-0016-disk-info-sources-root-and-tests.md
const FAILING_LIMIT: Duration = Duration::from_mins(10);
const REPORT_PAUSE: Duration = Duration::from_millis(500);
const RATE_DELAY: Duration = Duration::from_secs(3);

/// The result of a surface test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Surface {
    /// Bytes per second in parts of equal size, from the start to the end.
    /// `None` where something could not be read, and for parts not reached.
    pub places: Vec<Option<u64>>,
    /// Bytes read, the unreadable ones included.
    pub checked: u64,
    /// Where the 4 KiB blocks start that could not be read.
    pub bad_blocks: Vec<u64>,
    /// Too much could not be read, or the device stopped answering, so the test
    /// ended early.
    pub stopped: bool,
}

impl Surface {
    /// Something could not be read, or the test ended early.
    #[must_use]
    pub fn has_failed(&self) -> bool {
        self.stopped || !self.bad_blocks.is_empty()
    }
}

pub(crate) fn read_surface(
    device: &mut RawDevice,
    report: &mut dyn FnMut(Progress),
) -> Result<Surface, TestError> {
    if device.size() == 0 {
        return Err(TestError::TooSmall);
    }
    let failing = device.failing();
    let mut scan = Scan {
        device,
        report,
        start: Instant::now(),
        shown: None,
        failing,
        checked: 0,
        bad_blocks: Vec::new(),
    };
    let mut parts = vec![(0_u64, 0_f64, true); PLACES];
    let size = scan.device.size();
    while scan.checked < size && !scan.is_over() {
        let offset = scan.checked;
        let len = usize::try_from(size - offset).map_or(CHUNK, |left| left.min(CHUNK));
        let start = Instant::now();
        let is_good = scan.read(offset, len) || scan.find_bad_blocks(offset, len);
        let place = usize::try_from(share(offset, size, PLACES as u64));
        if let Some(part) = place.ok().and_then(|place| parts.get_mut(place)) {
            part.0 += len as u64;
            part.1 += start.elapsed().as_secs_f64();
            part.2 &= is_good;
        }
        if scan.device.stuck_at().is_none() {
            scan.checked += len as u64;
        }
    }
    let places = parts.into_iter().map(|(bytes, seconds, is_good)| {
        (is_good && bytes > 0).then(|| bytes_per_second(bytes, seconds))
    });
    Ok(Surface {
        places: places.collect(),
        checked: scan.checked,
        stopped: scan.is_over(),
        bad_blocks: scan.bad_blocks,
    })
}

struct Scan<'a> {
    device: &'a mut RawDevice,
    report: &'a mut dyn FnMut(Progress),
    start: Instant,
    shown: Option<Instant>,
    failing: Duration,
    checked: u64,
    bad_blocks: Vec<u64>,
}

impl Scan<'_> {
    fn is_over(&self) -> bool {
        self.device.stuck_at().is_some()
            || self.bad_blocks.len() >= MAX_BAD_BLOCKS
            || self.device.failing().saturating_sub(self.failing) >= FAILING_LIMIT
    }

    fn progress(&self) -> Progress {
        let total = self.device.size();
        let elapsed = self.start.elapsed();
        let rate =
            (elapsed >= RATE_DELAY).then(|| bytes_per_second(self.checked, elapsed.as_secs_f64()));
        Progress {
            reading: Some(Reading {
                done: self.checked,
                total,
                rate,
                bad_blocks: self.bad_blocks.len(),
            }),
            ..Progress::new(Step::Surface, share(self.checked, total, 100))
        }
    }

    fn read(&mut self, offset: u64, len: usize) -> bool {
        let progress = self.progress();
        if self
            .shown
            .is_none_or(|shown| shown.elapsed() >= REPORT_PAUSE)
        {
            self.shown = Some(Instant::now());
            (self.report)(progress.clone());
        }
        let mut on_silence = |seconds| {
            (self.report)(Progress {
                silence: Some(seconds),
                ..progress.clone()
            });
        };
        self.device.read(offset, len, &mut on_silence).is_ok()
    }

    fn find_bad_blocks(&mut self, offset: u64, len: usize) -> bool {
        let count = self.bad_blocks.len();
        for start in (0..len).step_by(BLOCK) {
            if self.is_over() {
                return false;
            }
            let block = offset + start as u64;
            if !self.read(block, BLOCK) && self.device.stuck_at().is_none() {
                self.bad_blocks.push(block);
            }
        }
        self.bad_blocks.len() == count
    }
}

fn share(offset: u64, size: u64, parts: u64) -> u64 {
    let share = u128::from(offset) * u128::from(parts) / u128::from(size.max(1));
    u64::try_from(share).unwrap_or(parts)
}

#[cfg(test)]
mod tests {
    use std::io::ErrorKind;

    use super::*;

    fn read(real: u64, claimed: u64) -> Option<Surface> {
        // Some file systems refuse O_DIRECT: docs/specs/SPEC-0008-disks.md
        let file = tempfile::NamedTempFile::new().unwrap();
        file.as_file().set_len(real).unwrap();
        let mut device = match RawDevice::open(file.path(), claimed) {
            Err(TestError::Open(err)) if err.kind() == ErrorKind::InvalidInput => return None,
            result => result.unwrap(),
        };
        Some(read_surface(&mut device, &mut |_| {}).unwrap())
    }

    #[test]
    fn a_device_that_stops_answering_keeps_what_was_read() {
        let open = || {
            Ok(|_: &mut [u8], offset| {
                if offset >= 2 * CHUNK as u64 {
                    std::thread::sleep(Duration::from_mins(1));
                }
                Ok(())
            })
        };
        let size = 4 * CHUNK as u64;
        let mut device = RawDevice::start(size, Duration::from_secs(1), open).unwrap();
        let mut seen = Vec::new();
        let mut report = |progress: Progress| seen.extend(progress.reading);
        let surface = read_surface(&mut device, &mut report).unwrap();
        assert_eq!(surface.checked, 2 * CHUNK as u64);
        assert_eq!(device.stuck_at(), Some(2 * CHUNK as u64));
        assert!(surface.stopped && surface.has_failed());
        assert_eq!(surface.bad_blocks, Vec::<u64>::new());
        assert_eq!(seen[0].total, size);
    }

    #[test]
    fn every_byte_is_read() {
        let Some(surface) = read(300 << 20, 300 << 20) else {
            return;
        };
        assert_eq!(surface.checked, 300 << 20);
        assert_eq!(surface.bad_blocks, Vec::<u64>::new());
        assert!(surface.places.iter().all(Option::is_some));
        assert!(!surface.stopped);
    }

    #[test]
    fn blocks_that_cannot_be_read_are_named() {
        let Some(surface) = read(1 << 20, (1 << 20) + 3 * BLOCK as u64) else {
            return;
        };
        let end = 1 << 20;
        assert_eq!(surface.bad_blocks, [end, end + 4096, end + 8192]);
        assert_eq!(surface.places[0], None);
        assert!(!surface.stopped);

        let surface = read(BLOCK as u64, 8 << 20).unwrap();
        assert_eq!(surface.bad_blocks.len(), MAX_BAD_BLOCKS);
        assert!(surface.stopped);
        assert_eq!(surface.checked, 4 << 20);
    }
}
