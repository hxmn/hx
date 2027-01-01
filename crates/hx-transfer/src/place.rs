//! Putting one file in place without overwriting another (ADR-0018).

use std::fs::{self, File, FileTimes, Metadata};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::name::Target;

/// Renames `from` to `target`, or to the next counter that is free.
///
/// # Errors
///
/// Fails when the directory cannot be written, and with
/// [`ErrorKind::CrossesDevices`] when `from` is on another file system. `from`
/// is still there then.
pub fn place(from: &Path, target: &Target) -> io::Result<PathBuf> {
    let mut target = target.clone();
    loop {
        let path = target.path();
        match File::create_new(&path) {
            Ok(_) => {
                return match fs::rename(from, &path) {
                    Ok(()) => Ok(path),
                    Err(err) => {
                        let _ = fs::remove_file(&path);
                        Err(err)
                    }
                };
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => target = target.into_next(),
            Err(err) => return Err(err),
        }
    }
}

/// A name for a file that is being written to `dir`.
#[must_use]
pub fn temporary_path(dir: &Path) -> PathBuf {
    static NUMBER: AtomicU64 = AtomicU64::new(0);
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    dir.join(format!(".hx-{}-{number}.tmp", std::process::id()))
}

/// Gives the file or directory at `path` the times in `metadata`, if the file
/// system can store them.
pub fn set_times(path: &Path, metadata: &Metadata) {
    let mut times = FileTimes::new();
    if let Ok(modified) = metadata.modified() {
        times = times.set_modified(modified);
    }
    if let Ok(accessed) = metadata.accessed() {
        times = times.set_accessed(accessed);
    }
    let _ = File::open(path).and_then(|file| file.set_times(times));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_never_replaces_another() {
        let tmp = tempfile::tempdir().unwrap();
        let (from, to) = (tmp.path().join("from"), tmp.path().join("to.txt"));
        fs::write(&to, "old").unwrap();
        fs::write(tmp.path().join("to-1.txt"), "older").unwrap();
        fs::write(&from, "new").unwrap();
        let placed = place(&from, &Target::new(to.clone())).unwrap();
        assert_eq!(placed, tmp.path().join("to-2.txt"));
        assert_eq!(fs::read_to_string(&placed).unwrap(), "new");
        assert_eq!(fs::read_to_string(&to).unwrap(), "old");
        assert!(!from.exists());
    }

    #[test]
    fn a_failure_leaves_nothing_behind() {
        let tmp = tempfile::tempdir().unwrap();
        let to = tmp.path().join("to");
        assert!(place(&tmp.path().join("missing"), &Target::new(to.clone())).is_err());
        assert!(!to.exists());
    }

    #[test]
    fn temporary_names_are_hidden_and_differ() {
        let first = temporary_path(Path::new("/d"));
        assert!(first.to_str().unwrap().starts_with("/d/.hx-"));
        assert_ne!(first, temporary_path(Path::new("/d")));
    }
}
