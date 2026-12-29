//! hx's side of the root helper: starts it with `sudo` and talks to it.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use hx_shuttle_root::helper;
use hx_shuttle_root::ipc::{self, Notice, Reader, Request};
use hx_shuttle_root::policy::Policy;
use tokio::net::UnixListener;
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio::task::JoinError;

const STOP_TIMEOUT: Duration = Duration::from_secs(15);

// A variable is ignored by a sudo that does not know it: docs/specs/SPEC-0002-ssh.md
const SUDO_PROMPT: (&str, &str) = ("SUDO_PROMPT", "sudo password for this computer: ");

/// Why there is no lock.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// The helper would have no way to talk to hx.
    #[error("cannot make a socket")]
    Socket(#[source] io::Error),
    /// There is no sudo.
    #[error("cannot run sudo")]
    Sudo(#[source] io::Error),
    /// sudo refused, or the helper did not like what it saw.
    #[error("the root helper did not start")]
    NotStarted,
    /// Something else answered.
    #[error("the root helper does not run as root")]
    NotRoot,
    /// Reading from or writing to the helper failed.
    #[error("cannot talk to the root helper")]
    Talk(#[from] io::Error),
    /// Waiting for the helper was cut short.
    #[error(transparent)]
    Task(#[from] JoinError),
    /// The helper undid everything, and this is why.
    #[error("{0}")]
    Refused(String),
    /// The helper gave no reason.
    #[error("the root helper ended early")]
    EndedEarly,
    /// The device did not come with the message.
    #[error("the root helper sent no TUN device")]
    NoDevice,
}

/// Why the lock is still on, or part of it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StopError {
    /// Nobody can undo the lock.
    #[error("the root helper is gone and the lock is still on; run hx shuttle --unlock")]
    HelperGone,
    /// The helper could not undo everything.
    #[error("{}; run hx shuttle --unlock", .0.join("; "))]
    NotUndone(Vec<String>),
    /// The helper did not say that it is done.
    #[error("the root helper did not undo the lock; run hx shuttle --unlock")]
    NoAnswer,
}

/// Why a crashed run was not undone.
#[derive(Debug, thiserror::Error)]
pub enum UnlockError {
    /// There is no sudo.
    #[error("cannot run sudo")]
    Sudo(#[source] io::Error),
    /// sudo refused, or the helper has printed what is left.
    #[error("the machine may still be locked")]
    NotUndone,
}

/// hx's end of the socket to the helper.
pub struct RootHelper {
    stream: UnixStream,
    notices: mpsc::UnboundedReceiver<Notice>,
}

/// What the helper has set up.
pub struct Locked {
    /// The TUN device.
    pub device: OwnedFd,
    /// Its name.
    pub tun: String,
    /// The local networks that stay reachable.
    pub local: Vec<ipnet::Ipv4Net>,
    /// What does not work, though the lock is on.
    pub notes: Vec<String>,
}

fn sudo_command(ask: bool) -> Command {
    let mut command = Command::new("sudo");
    command.env(SUDO_PROMPT.0, SUDO_PROMPT.1);
    if !ask {
        command.arg("-n");
    }
    command
}

/// Whether `sudo` works without asking.
pub async fn is_sudo_free() -> bool {
    let status = sudo_command(false)
        .arg("true")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await;
    status.is_ok_and(|status| status.success())
}

/// Takes the lock. An error means that nothing is locked.
///
/// # Errors
///
/// Fails when sudo refuses, and when the helper cannot take the lock.
pub async fn lock(
    hx: &Path,
    host: String,
    policy: Policy,
    ask: bool,
) -> Result<(RootHelper, Locked), StartError> {
    let dir = PrivateDir::new().map_err(StartError::Socket)?;
    let socket = dir.0.join("root");
    let listener = UnixListener::bind(&socket).map_err(StartError::Socket)?;
    let mut child = sudo_command(ask)
        .arg("--")
        .arg(hx)
        .args([OsStr::new(helper::SUBCOMMAND), socket.as_os_str()])
        .kill_on_drop(true)
        .spawn()
        .map_err(StartError::Sudo)?;
    let accepted = tokio::select! {
        accepted = listener.accept() => accepted,
        status = child.wait() => {
            if !status.map_err(StartError::Sudo)?.success() {
                return Err(StartError::NotStarted);
            }
            listener.accept().await
        }
    };
    let (stream, _) = accepted?;
    let peer = stream.peer_cred()?;
    if peer.uid() != 0 {
        return Err(StartError::NotRoot);
    }
    let _ = child.wait().await;
    let stream = stream.into_std()?;
    stream.set_nonblocking(false)?;
    ipc::send(&stream, &Request::Start { host, policy }, None)?;

    let reader = Reader::new(stream.try_clone()?);
    let first = tokio::task::spawn_blocking(move || {
        let mut reader = reader;
        let notice = reader.receive::<Notice>();
        (notice, reader)
    });
    let (notice, mut reader) = first.await?;
    let locked = match notice? {
        Some(Notice::Locked {
            tun, local, notes, ..
        }) => {
            let device = reader.take_fd().ok_or(StartError::NoDevice)?;
            Locked {
                device,
                tun,
                local,
                notes,
            }
        }
        Some(Notice::Failed(message)) => return Err(StartError::Refused(message)),
        _ => return Err(StartError::EndedEarly),
    };
    let (sender, notices) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        while let Ok(Some(notice)) = reader.receive() {
            if sender.send(notice).is_err() {
                return;
            }
        }
    });
    Ok((RootHelper { stream, notices }, locked))
}

impl RootHelper {
    /// The next notice, or `None` when the helper is gone.
    pub async fn next_notice(&mut self) -> Option<Notice> {
        self.notices.recv().await
    }

    /// Asks for this UDP port of the server to be opened. The answer is a
    /// notice. An error means that the helper is gone.
    ///
    /// # Errors
    ///
    /// Fails when the helper is gone.
    pub fn request_fast_path(&self, port: Option<u16>) -> io::Result<()> {
        ipc::send(&self.stream, &Request::FastPath(port), None)
    }

    /// Undoes the lock. An error means that something is left behind.
    ///
    /// # Errors
    ///
    /// Fails when the helper is gone, does not answer in time, or could not
    /// undo everything.
    pub async fn stop(mut self) -> Result<(), StopError> {
        ipc::send(&self.stream, &Request::Stop, None).map_err(|_| StopError::HelperGone)?;
        let stopped = async {
            loop {
                match self.notices.recv().await {
                    Some(Notice::Stopped(problems)) => return Some(problems),
                    Some(_) => {}
                    None => return None,
                }
            }
        };
        match tokio::time::timeout(STOP_TIMEOUT, stopped).await {
            Ok(Some(problems)) if problems.is_empty() => Ok(()),
            Ok(Some(problems)) => Err(StopError::NotUndone(problems)),
            _ => Err(StopError::NoAnswer),
        }
    }
}

/// Runs the helper once more to undo what a crashed run left behind.
///
/// # Errors
///
/// Fails when sudo does, or when something could not be undone.
pub async fn unlock(hx: &Path, ask: bool) -> Result<(), UnlockError> {
    let status = sudo_command(ask)
        .arg("--")
        .arg(hx)
        .args([helper::SUBCOMMAND, helper::UNLOCK])
        .status()
        .await;
    match status {
        Ok(status) if status.success() => Ok(()),
        Ok(_) => Err(UnlockError::NotUndone),
        Err(err) => Err(UnlockError::Sudo(err)),
    }
}

struct PrivateDir(PathBuf);

impl PrivateDir {
    fn new() -> io::Result<Self> {
        let base = std::env::temp_dir();
        for attempt in 0..100 {
            let path = base.join(format!("hx-shuttle-{}-{attempt}", std::process::id()));
            match fs::DirBuilder::new().mode(0o700).create(&path) {
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
                result => return result.map(|()| Self(path)),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }
}

impl Drop for PrivateDir {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("root"));
        let _ = fs::remove_dir(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn the_socket_directory_is_private_and_temporary() {
        let dir = PrivateDir::new().unwrap();
        let path = dir.0.clone();
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        drop(dir);
        assert!(!path.exists());
    }
}
