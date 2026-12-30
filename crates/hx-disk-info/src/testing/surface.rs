//! Reading every byte of a device.

use std::path::Path;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use super::device::BLOCK;
use super::{PLACES, Progress, RawDevice, Step, TestError, bytes_per_second};

const CHUNK: usize = 4 * 1024 * 1024;
const MAX_BAD_BLOCKS: usize = 100;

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
    /// Too many blocks were bad, so the test ended early.
    pub stopped: bool,
}

/// Reads all `size` bytes of the device at `path`.
///
/// # Errors
///
/// Fails when the device cannot be opened or is empty.
pub fn read_surface(
    path: &Path,
    size: u64,
    report: &mut dyn FnMut(Progress),
) -> Result<Surface, TestError> {
    let mut device = RawDevice::open(path, size)?;
    if device.size() == 0 {
        return Err(TestError::TooSmall);
    }
    let mut parts = vec![(0_u64, 0_f64, true); PLACES];
    let mut surface = Surface {
        places: Vec::new(),
        checked: 0,
        bad_blocks: Vec::new(),
        stopped: false,
    };
    let mut reported = None;
    while surface.checked < device.size() {
        let offset = surface.checked;
        let percent = share(offset, device.size(), 100);
        if reported != Some(percent) {
            reported = Some(percent);
            report(Progress {
                step: Step::Surface,
                percent,
            });
        }
        let len = usize::try_from(device.size() - offset).map_or(CHUNK, |left| left.min(CHUNK));
        let start = Instant::now();
        let is_good = device.read(offset, len).is_ok()
            || find_bad_blocks(&mut device, offset, len, &mut surface.bad_blocks);
        let place = usize::try_from(share(offset, device.size(), PLACES as u64));
        if let Some(part) = place.ok().and_then(|place| parts.get_mut(place)) {
            part.0 += len as u64;
            part.1 += start.elapsed().as_secs_f64();
            part.2 &= is_good;
        }
        surface.checked += len as u64;
        if surface.bad_blocks.len() >= MAX_BAD_BLOCKS {
            surface.stopped = true;
            break;
        }
    }
    surface.places = parts
        .into_iter()
        .map(|(bytes, seconds, is_good)| {
            (is_good && bytes > 0).then(|| bytes_per_second(bytes, seconds))
        })
        .collect();
    Ok(surface)
}

fn share(offset: u64, size: u64, parts: u64) -> u64 {
    let share = u128::from(offset) * u128::from(parts) / u128::from(size.max(1));
    u64::try_from(share).unwrap_or(parts)
}

fn find_bad_blocks(
    device: &mut RawDevice,
    offset: u64,
    len: usize,
    bad_blocks: &mut Vec<u64>,
) -> bool {
    let count = bad_blocks.len();
    for start in (0..len).step_by(BLOCK) {
        let block = offset + start as u64;
        if bad_blocks.len() < MAX_BAD_BLOCKS && device.read(block, BLOCK).is_err() {
            bad_blocks.push(block);
        }
    }
    bad_blocks.len() == count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(real: u64, claimed: u64) -> Option<Surface> {
        // Some file systems refuse O_DIRECT: docs/specs/SPEC-0008-disks.md
        let file = tempfile::NamedTempFile::new().unwrap();
        file.as_file().set_len(real).unwrap();
        match read_surface(file.path(), claimed, &mut |_| {}) {
            Err(TestError::Open(err)) if err.kind() == std::io::ErrorKind::InvalidInput => None,
            result => Some(result.unwrap()),
        }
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
