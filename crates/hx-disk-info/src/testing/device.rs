use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use super::TestError;

/// Every place and length of a read is a multiple of this.
pub const BLOCK: usize = 4096;

// Why these limits: docs/adrs/ADR-0016-disk-info-sources-root-and-tests.md
pub const READ_LIMIT: Duration = Duration::from_mins(3);
const TICK: Duration = Duration::from_secs(1);
const QUIET: Duration = Duration::from_secs(5);

/// A device that is read past the page cache, by a thread of its own: nobody
/// can interrupt a read of a device that does not answer.
pub struct RawDevice {
    jobs: Sender<(u64, usize)>,
    answers: Receiver<io::Result<Duration>>,
    size: u64,
    limit: Duration,
    failing: Duration,
    stuck_at: Option<u64>,
}

impl RawDevice {
    pub fn open(path: &Path, size: u64) -> Result<Self, TestError> {
        let path = path.to_path_buf();
        Self::start(size, READ_LIMIT, move || {
            let file = open_uncached(&path)?;
            Ok(move |buffer: &mut [u8], offset| file.read_exact_at(buffer, offset))
        })
    }

    pub fn start<R>(
        size: u64,
        limit: Duration,
        open: impl FnOnce() -> io::Result<R> + Send + 'static,
    ) -> Result<Self, TestError>
    where
        R: FnMut(&mut [u8], u64) -> io::Result<()>,
    {
        let (jobs, receiver) = channel();
        let (sender, answers) = channel();
        thread::spawn(move || work(open, &receiver, &sender));
        let mut device = Self {
            jobs,
            answers,
            size: size - size % BLOCK as u64,
            limit,
            failing: Duration::ZERO,
            stuck_at: None,
        };
        let opened = device.wait(0, &mut |_| {});
        opened.map_err(TestError::Open)?;
        Ok(device)
    }

    /// The size, without a last part that is no whole block.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Where it stopped answering. Every later read fails at once.
    pub fn stuck_at(&self) -> Option<u64> {
        self.stuck_at
    }

    /// How long all reads took that failed.
    pub fn failing(&self) -> Duration {
        self.failing
    }

    /// Reads and says how long it took. `on_silence` hears each second for how
    /// many seconds there was no answer, once that is unusual.
    pub fn read(
        &mut self,
        offset: u64,
        len: usize,
        on_silence: &mut dyn FnMut(u64),
    ) -> io::Result<Duration> {
        if self.stuck_at.is_some() || self.jobs.send((offset, len)).is_err() {
            return Err(self.no_answer());
        }
        let start = Instant::now();
        let answer = self.wait(offset, on_silence);
        if answer.is_err() {
            self.failing += start.elapsed();
        }
        answer
    }

    fn wait(&mut self, offset: u64, on_silence: &mut dyn FnMut(u64)) -> io::Result<Duration> {
        let start = Instant::now();
        loop {
            let left = self.limit.saturating_sub(start.elapsed());
            match self.answers.recv_timeout(left.min(TICK)) {
                Ok(answer) => return answer,
                Err(RecvTimeoutError::Timeout) if start.elapsed() < self.limit => {
                    if start.elapsed() >= QUIET {
                        on_silence(start.elapsed().as_secs());
                    }
                }
                Err(_) => {
                    self.stuck_at = Some(offset);
                    return Err(self.no_answer());
                }
            }
        }
    }

    fn no_answer(&self) -> io::Error {
        let seconds = self.limit.as_secs();
        let text = format!("it did not answer for {seconds} s");
        io::Error::new(ErrorKind::TimedOut, text)
    }
}

fn work<R>(
    open: impl FnOnce() -> io::Result<R>,
    jobs: &Receiver<(u64, usize)>,
    answers: &Sender<io::Result<Duration>>,
) where
    R: FnMut(&mut [u8], u64) -> io::Result<()>,
{
    let mut read = match open() {
        Ok(read) => read,
        Err(err) => {
            answers.send(Err(err)).ok();
            return;
        }
    };
    let mut is_heard = answers.send(Ok(Duration::ZERO)).is_ok();
    let mut memory = Vec::new();
    while is_heard && let Ok((offset, len)) = jobs.recv() {
        memory.resize(len + BLOCK, 0);
        // O_DIRECT needs an aligned buffer: docs/specs/SPEC-0008-disks.md
        let start = memory.as_ptr().align_offset(BLOCK);
        let buffer = memory.get_mut(start..).and_then(|it| it.get_mut(..len));
        let begin = Instant::now();
        let result = match buffer {
            Some(buffer) => read(buffer, offset),
            None => Err(ErrorKind::OutOfMemory.into()),
        };
        is_heard = answers.send(result.map(|()| begin.elapsed())).is_ok();
    }
}

#[cfg(target_os = "linux")]
fn open_uncached(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;

    let direct = rustix::fs::OFlags::DIRECT.bits().cast_signed();
    OpenOptions::new()
        .read(true)
        .custom_flags(direct)
        .open(path)
}

#[cfg(not(target_os = "linux"))]
fn open_uncached(path: &Path) -> io::Result<File> {
    OpenOptions::new().read(true).open(raw_path(path))
}

#[cfg_attr(
    target_os = "linux",
    expect(dead_code, reason = "only macOS has raw devices")
)]
fn raw_path(path: &Path) -> PathBuf {
    let id = path.strip_prefix("/dev").ok().and_then(Path::to_str);
    match id.filter(|id| id.starts_with("disk")) {
        Some(id) => Path::new("/dev").join(format!("r{id}")),
        None => path.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_that_stops_answering_is_given_up() {
        let limit = Duration::from_millis(500);
        let open = || {
            Ok(|_: &mut [u8], offset| {
                if offset > 0 {
                    thread::sleep(Duration::from_mins(1));
                }
                Ok(())
            })
        };
        let mut device = RawDevice::start(1 << 20, limit, open).unwrap();
        assert!(device.read(0, BLOCK, &mut |_| {}).is_ok());
        assert_eq!(device.stuck_at(), None);
        let start = Instant::now();
        for offset in [8192, 0, 0] {
            let error = device.read(offset, BLOCK, &mut |_| {}).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::TimedOut);
        }
        assert!(start.elapsed() < Duration::from_secs(20));
        assert_eq!(device.stuck_at(), Some(8192));
        assert!(device.failing() >= limit);
    }

    #[test]
    fn a_device_that_cannot_be_opened_in_time_is_an_error() {
        let open = || {
            thread::sleep(Duration::from_mins(1));
            Ok(|_: &mut [u8], _| Ok(()))
        };
        let result = RawDevice::start(1 << 20, Duration::from_millis(50), open);
        assert!(matches!(result, Err(TestError::Open(err)) if err.kind() == ErrorKind::TimedOut));
    }
}
