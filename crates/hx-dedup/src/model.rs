//! The values `hx dedup` works with.

use std::fs::Metadata;
use std::path::{Path, PathBuf};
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
    /// Every mode, in the order help and errors list them.
    pub const ALL: [Mode; 3] = [Mode::Delete, Mode::Symlink, Mode::Hardlink];

    /// The name used on the command line and in reports.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Mode::Delete => "delete",
            Mode::Symlink => "symlink",
            Mode::Hardlink => "hardlink",
        }
    }

    /// The mode called `name`, in exactly that spelling.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|mode| mode.name() == name)
    }

    /// `delete, symlink, hardlink`
    pub fn names() -> String {
        Mode::ALL.map(Mode::name).join(", ")
    }
}

/// The directories a run works on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dirs {
    /// One directory whose files are compared with each other.
    Single(PathBuf),
    /// Files to remove in one place, and files to keep in others.
    Separate {
        /// Where the files to remove are.
        duplicates: PathBuf,
        /// Where the files to keep are.
        originals: Vec<PathBuf>,
    },
}

impl Dirs {
    /// The only directory in which anything is changed.
    #[must_use]
    pub fn duplicates(&self) -> &Path {
        match self {
            Dirs::Single(dir) => dir,
            Dirs::Separate { duplicates, .. } => duplicates,
        }
    }

    /// Where the files to keep are. For [`Dirs::Single`] that is the same
    /// directory.
    #[must_use]
    pub fn originals(&self) -> &[PathBuf] {
        match self {
            Dirs::Single(dir) => std::slice::from_ref(dir),
            Dirs::Separate { originals, .. } => originals,
        }
    }
}

/// A regular file seen by the walk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedFile {
    /// Path of the file, below the directory that was walked.
    pub path: PathBuf,
    /// Length in bytes.
    pub size: u64,
    /// Nanoseconds since the Unix epoch; `None` when unknown or earlier.
    pub modified_nanos: Option<u64>,
    /// The file's device; 0 where the platform has none.
    pub device: u64,
    /// The file's inode; 0 where the platform has none.
    pub inode: u64,
}

impl ScannedFile {
    /// Takes what hx needs from the metadata of the file at `path`.
    pub fn new(path: PathBuf, metadata: &Metadata) -> Self {
        let (device, inode) = device_and_inode(metadata);
        Self {
            path,
            size: metadata.len(),
            modified_nanos: metadata.modified().ok().and_then(unix_nanos),
            device,
            inode,
        }
    }

    /// Whether both are the same file on disk.
    #[must_use]
    pub fn is_same_file(&self, other: &ScannedFile) -> bool {
        self.inode != 0 && self.device == other.device && self.inode == other.inode
    }
}

/// Device and inode of a file; `(0, 0)` where the platform has none.
#[must_use]
pub fn device_and_inode(metadata: &Metadata) -> (u64, u64) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (metadata.dev(), metadata.ino())
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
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
    /// The file to remove or replace.
    pub duplicate: PathBuf,
    /// The file with the same content that stays.
    pub original: PathBuf,
    /// Length of either file.
    pub size_bytes: u64,
}

/// Something that could not be read; it is left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    /// The file or directory.
    pub path: PathBuf,
    /// Why it could not be read.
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
    fn a_single_directory_holds_both_sides() {
        let dirs = Dirs::Single(PathBuf::from("/d"));
        assert_eq!(dirs.duplicates(), Path::new("/d"));
        assert_eq!(dirs.originals(), [PathBuf::from("/d")]);
    }

    #[test]
    fn a_scanned_file_takes_its_values_from_the_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        std::fs::write(&path, b"abc").unwrap();
        let file = ScannedFile::new(path.clone(), &std::fs::metadata(&path).unwrap());
        assert_eq!(file.size, 3);
        assert!(file.modified_nanos.is_some());
        assert!(file.is_same_file(&file));
        let other = dir.path().join("b");
        std::fs::write(&other, b"abc").unwrap();
        let other = ScannedFile::new(other.clone(), &std::fs::metadata(&other).unwrap());
        assert!(!file.is_same_file(&other));
    }
}
