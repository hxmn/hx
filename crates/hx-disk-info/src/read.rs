//! Reading what every user may see.

use std::fs;
use std::io;
use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};

use crate::linux::Linux;
use crate::macos;
use crate::model::{DiskInfo, Drive, Space};

/// Why nothing is known about a device.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    /// The path cannot be looked at.
    #[error("cannot read {}", path.display())]
    Path {
        /// The path.
        path: PathBuf,
        /// Why not.
        source: io::Error,
    },
    /// The path is something else.
    #[error("{} is not a disk: expected a device such as {example}", path.display())]
    NotADisk {
        /// The path.
        path: PathBuf,
        /// A path that would do on this system.
        example: &'static str,
    },
    /// The system does not say anything about the device.
    #[error("the system does not know the device {id}")]
    Unknown {
        /// The device.
        id: String,
    },
    /// `diskutil` did not answer.
    #[error("cannot run diskutil")]
    Diskutil(#[source] io::Error),
    /// `diskutil` said something else.
    #[error("cannot understand diskutil")]
    Plist(#[source] plist::Error),
}

/// Reads the layers and the drives of the block device at `path`.
///
/// # Errors
///
/// Fails when `path` is not a block device, and when the system says nothing
/// about it. Details that cannot be read are left out.
pub fn read_disk(path: &Path) -> Result<DiskInfo, ReadError> {
    let metadata = fs::metadata(path).map_err(|source| ReadError::Path {
        path: path.to_path_buf(),
        source,
    })?;
    let kind = metadata.file_type();
    if cfg!(target_os = "macos") {
        let id = macos::disk_id(path).filter(|_| kind.is_block_device() || kind.is_char_device());
        let id = id.ok_or_else(|| ReadError::NotADisk {
            path: path.to_path_buf(),
            example: "/dev/disk0",
        })?;
        return macos::read_disk(&id, &macos::run);
    }
    if !kind.is_block_device() {
        return Err(ReadError::NotADisk {
            path: path.to_path_buf(),
            example: "/dev/sda",
        });
    }
    // Unlike the one of std, this number has the type that major() takes: docs/specs/SPEC-0008-disks.md
    let stat = rustix::fs::stat(path).map_err(|errno| ReadError::Path {
        path: path.to_path_buf(),
        source: errno.into(),
    })?;
    let device = stat.st_rdev;
    Linux::default().read_disk(rustix::fs::major(device), rustix::fs::minor(device))
}

/// The drives of this computer, without devices that are made of files or
/// memory and without empty slots. In a virtual machine, its virtual drives.
///
/// # Errors
///
/// Fails when the system does not list its devices.
pub fn list_drives() -> Result<Vec<Drive>, ReadError> {
    if cfg!(target_os = "macos") {
        macos::list_drives(&macos::run)
    } else {
        Ok(Linux::default().list_drives())
    }
}

/// How full the file system mounted at `path` is.
#[must_use]
pub fn read_space(path: &Path) -> Option<Space> {
    let stat = rustix::fs::statvfs(path).ok()?;
    let total = stat.f_blocks.checked_mul(stat.f_frsize)?;
    if total == 0 {
        return None;
    }
    Some(Space {
        total,
        used: stat
            .f_blocks
            .saturating_sub(stat.f_bfree)
            .saturating_mul(stat.f_frsize),
        available: stat.f_bavail.saturating_mul(stat.f_frsize),
    })
}
