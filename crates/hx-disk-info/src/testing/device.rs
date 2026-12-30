use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use super::TestError;

/// Every place and length of a read is a multiple of this.
pub const BLOCK: usize = 4096;

/// A device that is read past the page cache.
pub struct RawDevice {
    file: File,
    size: u64,
    buffer: Vec<u8>,
}

impl RawDevice {
    pub fn open(path: &Path, size: u64) -> Result<Self, TestError> {
        let file = open_uncached(path).map_err(TestError::Open)?;
        Ok(Self {
            file,
            size: size - size % BLOCK as u64,
            buffer: Vec::new(),
        })
    }

    /// The size, without a last part that is no whole block.
    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn read(&mut self, offset: u64, len: usize) -> io::Result<()> {
        self.buffer.resize(len + BLOCK, 0);
        // O_DIRECT needs an aligned buffer: docs/specs/SPEC-0008-disks.md
        let start = self.buffer.as_ptr().align_offset(BLOCK);
        let buffer = self
            .buffer
            .get_mut(start..)
            .and_then(|rest| rest.get_mut(..len));
        let buffer = buffer.ok_or(ErrorKind::OutOfMemory)?;
        self.file.read_exact_at(buffer, offset)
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
