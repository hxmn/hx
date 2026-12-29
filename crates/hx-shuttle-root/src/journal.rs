//! What the helper changed, so that it can be undone after a crash
//! (`docs/specs/SPEC-0007-shuttle-root.md`).

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Write};
use std::net::SocketAddrV4;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use rustix::fs::{FlockOperation, flock};
use serde::{Deserialize, Serialize};

/// Emptied by a reboot, which also ends every change.
pub const STATE_DIR: &str = "/var/run/hx-shuttle";

const STATE_FILE: &str = "state.json";
const LOCK_FILE: &str = "lock";

/// One change to the system. Undoing it twice does no harm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Change {
    /// The rules of the lock.
    Filter,
    /// pf was enabled; this token releases it.
    PfToken(String),
    /// The TUN device and the routes through it.
    Tunnel(String),
    /// The system's resolver.
    Dns,
    /// The reverse path filter of an interface, and what it was.
    RpFilter {
        /// The name of the interface.
        interface: String,
        /// The value to set again.
        was: String,
    },
}

/// The contents of the state file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockState {
    /// The server as the user typed it.
    pub host: String,
    /// Its pinned address.
    pub server: SocketAddrV4,
    /// The helper that wrote this.
    pub pid: i32,
    /// hx is gone, and the lock stays.
    pub orphaned: bool,
    /// What to undo, oldest first.
    pub changes: Vec<Change>,
}

impl LockState {
    /// Adds a change unless it is known already. The first record of a
    /// setting holds its original value.
    pub fn add(&mut self, change: Change) {
        let known = self.changes.iter().any(|old| match (old, &change) {
            (Change::RpFilter { interface: a, .. }, Change::RpFilter { interface: b, .. }) => {
                a == b
            }
            (old, new) => old == new,
        });
        if !known {
            self.changes.push(change);
        }
    }
}

/// The directory with the state file and the lock file.
pub struct Journal {
    dir: PathBuf,
}

impl Journal {
    /// Keeps both files in `dir`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The state another run left behind. Any user may read it.
    ///
    /// # Errors
    ///
    /// Fails when there is a file that cannot be read or understood.
    pub fn read(&self) -> io::Result<Option<LockState>> {
        match fs::read(self.dir.join(STATE_FILE)) {
            Ok(text) => serde_json::from_slice(&text).map(Some).map_err(Into::into),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// Replaces the state file.
    ///
    /// # Errors
    ///
    /// Fails when the directory or the file cannot be written.
    pub fn write(&self, state: &LockState) -> io::Result<()> {
        self.create_dir()?;
        let new = self.dir.join("state.new");
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o644)
            .open(&new)?;
        file.write_all(&serde_json::to_vec_pretty(state)?)?;
        fs::rename(new, self.dir.join(STATE_FILE))
    }

    /// Removes the state file, if there is one.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be removed.
    pub fn remove(&self) -> io::Result<()> {
        match fs::remove_file(self.dir.join(STATE_FILE)) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        }
    }

    /// Takes the lock that allows one helper at a time. `None` when another
    /// one holds it. It is released when the file is dropped.
    ///
    /// # Errors
    ///
    /// Fails when the directory or the lock file cannot be used.
    pub fn try_lock(&self) -> io::Result<Option<File>> {
        self.create_dir()?;
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(self.dir.join(LOCK_FILE))?;
        match flock(&file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => Ok(Some(file)),
            Err(rustix::io::Errno::WOULDBLOCK) => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    fn create_dir(&self) -> io::Result<()> {
        let result = DirBuilder::new().mode(0o755).create(&self.dir);
        match result {
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            result => result,
        }
    }
}

impl Default for Journal {
    fn default() -> Self {
        Self::new(Path::new(STATE_DIR))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> LockState {
        LockState {
            host: "me@vps".into(),
            server: "203.0.113.1:22".parse().unwrap(),
            pid: 7,
            orphaned: false,
            changes: vec![Change::Filter],
        }
    }

    #[test]
    fn state_round_trips() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::new(tmp.path().join("hx-shuttle"));
        assert_eq!(journal.read().unwrap(), None);
        journal.write(&state()).unwrap();
        assert_eq!(journal.read().unwrap(), Some(state()));
        journal.remove().unwrap();
        journal.remove().unwrap();
        assert_eq!(journal.read().unwrap(), None);
    }

    #[test]
    fn the_first_value_of_a_setting_is_kept() {
        let mut state = state();
        let change = |was: &str| Change::RpFilter {
            interface: "eth0".into(),
            was: was.into(),
        };
        state.add(change("1"));
        state.add(change("2"));
        state.add(Change::Filter);
        assert_eq!(state.changes, [Change::Filter, change("1")]);
    }

    #[test]
    fn one_helper_at_a_time() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::new(tmp.path());
        let held = journal.try_lock().unwrap();
        assert!(held.is_some());
        assert!(journal.try_lock().unwrap().is_none());
        drop(held);
        assert!(journal.try_lock().unwrap().is_some());
    }
}
