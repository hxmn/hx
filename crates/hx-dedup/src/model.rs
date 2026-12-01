//! The values `hx dedup` works with.

use std::fs::Metadata;
use std::path::PathBuf;
use std::time::SystemTime;

/// What happens to a duplicate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Unlink it.
    #[default]
    Delete,
    /// Replace it with a symbolic link to its original.
    Symlink,
    /// Replace it with a hard link to its original.
    Hardlink,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Delete, Mode::Symlink, Mode::Hardlink];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Delete => "delete",
            Mode::Symlink => "symlink",
            Mode::Hardlink => "hardlink",
        }
    }

    pub fn from_name(name: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|mode| mode.name() == name)
    }

    /// `delete, symlink, hardlink`
    pub fn names() -> String {
        Mode::ALL.map(Mode::name).join(", ")
    }
}

/// A regular file seen by the walk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileInfo {
    pub path: PathBuf,
    pub size: u64,
    /// Nanoseconds since the Unix epoch; `None` when unknown or earlier.
    pub modified_ns: Option<u64>,
    /// Device and inode; both 0 where the platform has none.
    pub dev: u64,
    pub ino: u64,
}

impl FileInfo {
    pub fn new(path: PathBuf, meta: &Metadata) -> Self {
        let (dev, ino) = dev_ino(meta);
        Self {
            path,
            size: meta.len(),
            modified_ns: meta.modified().ok().and_then(unix_nanos),
            dev,
            ino,
        }
    }

    /// Whether both are the same file on disk.
    pub fn same_inode(&self, other: &FileInfo) -> bool {
        self.ino != 0 && self.dev == other.dev && self.ino == other.ino
    }
}

/// Device and inode of a file; `(0, 0)` where the platform has none.
pub fn dev_ino(meta: &Metadata) -> (u64, u64) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (meta.dev(), meta.ino())
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        (0, 0)
    }
}

fn unix_nanos(time: SystemTime) -> Option<u64> {
    let nanos = time.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_nanos();
    u64::try_from(nanos).ok()
}

/// A duplicate and the original it matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub duplicate: PathBuf,
    pub original: PathBuf,
    pub size_bytes: u64,
}

/// Something that could not be read; it is left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    pub path: PathBuf,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_names_round_trip() {
        for mode in Mode::ALL {
            assert_eq!(Mode::from_name(mode.name()), Some(mode));
        }
        assert_eq!(Mode::from_name("copy"), None);
        assert_eq!(Mode::names(), "delete, symlink, hardlink");
        assert_eq!(Mode::default(), Mode::Delete);
    }

    #[test]
    fn file_info_from_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        std::fs::write(&path, b"abc").unwrap();
        let info = FileInfo::new(path.clone(), &std::fs::metadata(&path).unwrap());
        assert_eq!(info.size, 3);
        assert!(info.modified_ns.is_some());
        assert!(info.same_inode(&info));
        let other = dir.path().join("b");
        std::fs::write(&other, b"abc").unwrap();
        let other = FileInfo::new(other.clone(), &std::fs::metadata(&other).unwrap());
        assert!(!info.same_inode(&other));
    }
}
