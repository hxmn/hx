//! hx's side of the root helper: starts it with `sudo` and talks to it.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use hx_shuttle_root::helper;
use hx_shuttle_root::ipc::{self, Notice, Reader, Request};
use hx_shuttle_root::policy::Policy;
use tokio::net::UnixListener;
use tokio::process::Command;
use tokio::sync::mpsc;

/// How long undoing may take.
const STOP_TIMEOUT: Duration = Duration::from_secs(15);

/// ssh may have asked for the server's password just before, and a bare
/// "Password:" would look like the same question again. As a variable, since
/// a `sudo` that does not know it ignores it.
const PROMPT: (&str, &str) = ("SUDO_PROMPT", "sudo password for this computer: ");

pub struct Root {
    stream: UnixStream,
    notices: mpsc::UnboundedReceiver<Notice>,
}

/// What the helper has set up.
pub struct Locked {
    pub device: OwnedFd,
    pub tun: String,
    pub local: Vec<ipnet::Ipv4Net>,
    pub notes: Vec<String>,
}

/// `sudo`, which never asks if `ask` is false.
fn sudo(ask: bool) -> Command {
    let mut command = Command::new("sudo");
    command.env(PROMPT.0, PROMPT.1);
    if !ask {
        command.arg("-n");
    }
    command
}

/// Whether `sudo` works without asking.
pub async fn sudo_is_free() -> bool {
    let status = sudo(false)
        .arg("true")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await;
    status.is_ok_and(|status| status.success())
}

/// Takes the lock. An error means that nothing is locked.
pub async fn lock(
    hx: &Path,
    host: String,
    policy: Policy,
    ask: bool,
) -> Result<(Root, Locked), String> {
    let dir = PrivateDir::new().map_err(|err| format!("cannot make a socket: {err}"))?;
    let socket = dir.0.join("root");
    let listener =
        UnixListener::bind(&socket).map_err(|err| format!("cannot make a socket: {err}"))?;
    let mut child = sudo(ask)
        .arg("--")
        .arg(hx)
        .args([OsStr::new(helper::SUBCOMMAND), socket.as_os_str()])
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| format!("cannot run sudo: {err}"))?;
    let accepted = tokio::select! {
        accepted = listener.accept() => accepted,
        status = child.wait() => match status {
            // The helper connects before sudo returns.
            Ok(status) if status.success() => listener.accept().await,
            status => return Err(failed(status)),
        },
    };
    let (stream, _) = accepted.map_err(|err| err.to_string())?;
    let peer = stream.peer_cred().map_err(|err| err.to_string())?;
    if peer.uid() != 0 {
        return Err("the root helper does not run as root".into());
    }
    // sudo ends as soon as the helper stands on its own.
    let _ = child.wait().await;
    let stream = stream.into_std().map_err(|err| err.to_string())?;
    stream
        .set_nonblocking(false)
        .map_err(|err| err.to_string())?;
    ipc::send(&stream, &Request::Start { host, policy }, None).map_err(|err| err.to_string())?;

    let reader = Reader::new(stream.try_clone().map_err(|err| err.to_string())?);
    let first = tokio::task::spawn_blocking(move || {
        let mut reader = reader;
        let notice = reader.receive::<Notice>();
        (notice, reader)
    });
    let (notice, mut reader) = first.await.map_err(|err| err.to_string())?;
    let locked = match notice {
        Ok(Some(Notice::Locked {
            tun, local, notes, ..
        })) => {
            let device = reader
                .take_fd()
                .ok_or("the root helper sent no TUN device")?;
            Locked {
                device,
                tun,
                local,
                notes,
            }
        }
        Ok(Some(Notice::Failed(message))) => return Err(message),
        Ok(_) => return Err("the root helper ended early".into()),
        Err(err) => return Err(format!("the root helper: {err}")),
    };
    let (sender, notices) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        while let Ok(Some(notice)) = reader.receive() {
            if sender.send(notice).is_err() {
                return;
            }
        }
    });
    Ok((Root { stream, notices }, locked))
}

fn failed(status: io::Result<ExitStatus>) -> String {
    match status {
        // sudo or the helper has said why.
        Ok(_) => "the root helper did not start".into(),
        Err(err) => format!("sudo: {err}"),
    }
}

impl Root {
    /// The next notice, or `None` when the helper is gone.
    pub async fn notice(&mut self) -> Option<Notice> {
        self.notices.recv().await
    }

    /// Asks for this UDP port of the server to be opened. The answer is a
    /// notice. An error means that the helper is gone.
    pub fn fast_path(&self, port: Option<u16>) -> io::Result<()> {
        ipc::send(&self.stream, &Request::FastPath(port), None)
    }

    /// Undoes the lock. An error means that something is left behind.
    pub async fn stop(mut self) -> Result<(), String> {
        let left = |why: String| format!("{why}; run hx shuttle --unlock");
        ipc::send(&self.stream, &Request::Stop, None)
            .map_err(|_| left("the root helper is gone and the lock is still on".into()))?;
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
            Ok(Some(problems)) => Err(left(problems.join("; "))),
            _ => Err(left("the root helper did not undo the lock".into())),
        }
    }
}

/// Runs the helper once more to undo what a crashed run left behind.
pub async fn unlock(hx: &Path, ask: bool) -> Result<(), String> {
    let status = sudo(ask)
        .arg("--")
        .arg(hx)
        .args([helper::SUBCOMMAND, helper::UNLOCK])
        .status()
        .await;
    match status {
        Ok(status) if status.success() => Ok(()),
        Ok(_) => Err("the machine may still be locked".into()),
        Err(err) => Err(format!("cannot run sudo: {err}")),
    }
}

/// A new directory that only this user can enter. Removed when dropped.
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
