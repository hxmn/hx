//! `hx __shuttle-root`: the process that runs as root (ADR-0009).

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, geteuid, kill_process, setsid};
use tun_rs::SyncDevice;

use crate::device;
use crate::ipc::{self, Notice, Reader, Request, error_text};
use crate::journal::{Journal, LockState};
use crate::lock::{self, Lock, LockError, Os};
use crate::network;
use crate::policy::{Openings, Policy, PolicyError};
use crate::system::{RealSystem, ToolError};
use crate::watch::watch;

/// The hidden subcommand that hx starts with sudo.
pub const SUBCOMMAND: &str = "__shuttle-root";
/// Its argument that undoes what a crashed run left behind.
pub const UNLOCK: &str = "--unlock";
const DETACHED: &str = "--detached";

const HANDOVER_TIMEOUT: Duration = Duration::from_secs(5);

/// Why the root helper did nothing, or not everything.
#[derive(Debug, thiserror::Error)]
pub enum HelperError {
    /// Started without root rights.
    #[error("{SUBCOMMAND} is started by hx shuttle, as root")]
    NotRoot,
    /// Started with other arguments than hx passes.
    #[error("{SUBCOMMAND} is started by hx shuttle")]
    WrongArguments,
    /// Not started by sudo.
    #[error("SUDO_UID is not set: start hx shuttle instead")]
    NoUser,
    /// `SUDO_UID` holds something else than a number.
    #[error("SUDO_UID is not a user id")]
    WrongUser,
    /// The process that outlives sudo cannot be started.
    #[error("cannot start the root helper")]
    Start(#[source] io::Error),
    /// That process gave up, and this is what it said.
    #[error("{0}")]
    GaveUp(String),
    /// The process cannot leave the session of the terminal.
    #[error("cannot detach")]
    Detach(#[source] io::Error),
    /// The socket is not one that the user alone can use.
    #[error("{}: {problem}", path.display())]
    Socket {
        /// The socket.
        path: PathBuf,
        /// What is wrong with it.
        problem: &'static str,
    },
    /// Nobody answers at the socket.
    #[error("cannot reach hx")]
    Connect(#[source] io::Error),
    /// Another user is at the other end of the socket.
    #[error("the socket belongs to another user")]
    WrongPeer,
    /// The lock of a crashed run cannot be used.
    #[error(transparent)]
    Lock(#[from] StartError),
    /// Some changes of a crashed run are still there.
    #[error("{}", lock::joined_texts(.0, "\n"))]
    NotUndone(Vec<LockError>),
    /// Reading from or writing to a pipe or the system failed.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Why the lock could not be taken.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// hx asked for more than it may open.
    #[error(transparent)]
    Policy(#[from] PolicyError),
    /// The directory of the state file cannot be used.
    #[error("cannot use {}", crate::journal::STATE_DIR)]
    StateDir(#[source] io::Error),
    /// It is unknown what an earlier run changed.
    #[error("cannot read the state file")]
    ReadState(#[source] io::Error),
    /// Another hx shuttle runs.
    #[error("hx shuttle is already running")]
    Running,
    /// The helper of a crashed run did not end in time.
    #[error("another hx shuttle does not let go of the lock")]
    Held,
    /// A crashed run left the lock on for another server.
    #[error("the machine is locked for {0}: run hx shuttle --unlock")]
    LockedFor(String),
    /// The addresses and routes of the machine cannot be read.
    #[error(transparent)]
    Tool(#[from] ToolError),
    /// The machine uses the whole range of the tunnel.
    #[error("every address for the tunnel is in use")]
    NoAddress,
    /// There is no TUN device.
    #[error("cannot open a TUN device")]
    Device(#[source] io::Error),
    /// A step of the lock failed.
    #[error(transparent)]
    Lock(#[from] LockError),
}

/// Runs `hx __shuttle-root <args>`.
///
/// # Errors
///
/// Fails when it was not started by hx through sudo, and with `--unlock` when
/// something could not be undone.
pub fn run(args: &[OsString]) -> Result<(), HelperError> {
    if !geteuid().is_root() {
        return Err(HelperError::NotRoot);
    }
    match args {
        [flag] if flag == UNLOCK => unlock(),
        [flag, socket] if flag == DETACHED => run_detached(Path::new(socket)),
        [socket] => start_detached(socket),
        _ => Err(HelperError::WrongArguments),
    }
}

fn start_detached(socket: &OsStr) -> Result<(), HelperError> {
    let uid = env::var_os("SUDO_UID").ok_or(HelperError::NoUser)?;
    let hx = env::current_exe()?;
    let mut child = Command::new(hx)
        .args([OsStr::new(SUBCOMMAND), OsStr::new(DETACHED), socket])
        .env_clear()
        .env("SUDO_UID", uid)
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(HelperError::Start)?;
    let mut line = String::new();
    if let Some(stdout) = child.stdout.take() {
        let _ = BufReader::new(stdout).read_line(&mut line);
    }
    if line == "ready\n" {
        return Ok(());
    }
    let mut message = String::new();
    if let Some(mut stderr) = child.stderr.take() {
        let _ = stderr.read_to_string(&mut message);
    }
    let message = message.trim();
    let message = message.strip_prefix("error: ").unwrap_or(message);
    Err(HelperError::GaveUp(message.to_string()))
}

fn run_detached(socket: &Path) -> Result<(), HelperError> {
    setsid().map_err(|err| HelperError::Detach(err.into()))?;
    let stream = connect(socket)?;
    writeln!(io::stdout(), "ready")?;
    serve(&stream);
    Ok(())
}

fn connect(socket: &Path) -> Result<UnixStream, HelperError> {
    let uid: u32 = env::var("SUDO_UID")
        .ok()
        .and_then(|uid| uid.parse().ok())
        .ok_or(HelperError::WrongUser)?;
    check_socket(socket, uid)?;
    let stream = UnixStream::connect(socket).map_err(HelperError::Connect)?;
    #[cfg(target_os = "linux")]
    {
        let peer = rustix::net::sockopt::socket_peercred(&stream).map_err(io::Error::from)?;
        if peer.uid.as_raw() != uid {
            return Err(HelperError::WrongPeer);
        }
    }
    Ok(stream)
}

fn check_socket(socket: &Path, uid: u32) -> Result<(), HelperError> {
    let refuse = |problem| {
        Err(HelperError::Socket {
            path: socket.to_path_buf(),
            problem,
        })
    };
    let dir = socket.parent().unwrap_or(Path::new("/"));
    let (Ok(dir), Ok(meta)) = (fs::symlink_metadata(dir), fs::symlink_metadata(socket)) else {
        return refuse("no such socket");
    };
    if !dir.is_dir() || dir.uid() != uid || dir.mode() & 0o077 != 0 {
        return refuse("its directory is not private to the user");
    }
    if !meta.file_type().is_socket() || meta.uid() != uid {
        return refuse("not a socket of the user");
    }
    Ok(())
}

fn serve(stream: &UnixStream) {
    let Ok(clone) = stream.try_clone() else {
        return;
    };
    let mut reader = Reader::new(clone);
    let Ok(Some(Request::Start { host, policy })) = reader.receive() else {
        return;
    };
    let started = start_lock(host, &policy);
    let (mut lock, device, notes, _held) = match started {
        Ok(started) => started,
        Err(err) => {
            let _ = ipc::send(stream, &Notice::Failed(error_text(&err)), None);
            return;
        }
    };
    let locked = Notice::Locked {
        tun: device.1.name.clone(),
        resolver: device.1.resolver,
        local: lock.openings().local.clone(),
        notes,
    };
    let _ = ipc::send(stream, &locked, Some(device.0.as_fd()));
    // The device must disappear when hx dies: docs/adrs/ADR-0009-shuttle-tunnel-and-lock.md
    let tun = device.1.name;
    drop(device.0);

    watch(&mut lock, reader, stream, &policy, &tun);
}

type Started = (
    Lock<RealSystem>,
    (SyncDevice, lock::TunDevice),
    Vec<String>,
    File,
);

fn start_lock(host: String, policy: &Policy) -> Result<Started, StartError> {
    policy.check()?;
    let journal = Journal::default();
    let held = take_lock_file(&journal)?;
    let old = journal.read().map_err(StartError::ReadState)?;
    let mut changes = Vec::new();
    if let Some(old) = old {
        if old.host != host {
            return Err(StartError::LockedFor(old.host));
        }
        changes = old.changes;
    }
    let mut system = RealSystem;
    let (addresses, routes) = network::read_network(&mut system)?;
    let net = network::free_tunnel_network(&addresses, &routes).ok_or(StartError::NoAddress)?;
    let (device, tunnel) = device::open(net).map_err(StartError::Device)?;
    let openings = Openings::new(policy, &network::connected_networks(&addresses));
    let state = LockState {
        host,
        server: policy.server,
        pid: rustix::process::getpid().as_raw_nonzero().get(),
        orphaned: false,
        changes,
    };
    let mut lock = Lock::new(
        Os::CURRENT,
        system,
        tunnel.clone(),
        openings,
        journal,
        state,
    );
    let notes = lock.apply()?;
    Ok((lock, (device, tunnel), notes, held))
}

fn take_lock_file(journal: &Journal) -> Result<File, StartError> {
    let deadline = Instant::now() + HANDOVER_TIMEOUT;
    let mut told = false;
    loop {
        if let Some(file) = journal.try_lock().map_err(StartError::StateDir)? {
            return Ok(file);
        }
        // The lock holder is alive, so its pid is valid: docs/adrs/ADR-0009-shuttle-tunnel-and-lock.md
        match journal.read().map_err(StartError::StateDir)? {
            Some(state) if state.orphaned => {
                if !told && let Some(pid) = Pid::from_raw(state.pid) {
                    let _ = kill_process(pid, Signal::TERM);
                    told = true;
                }
            }
            Some(_) => return Err(StartError::Running),
            None => {}
        }
        if Instant::now() > deadline {
            return Err(StartError::Held);
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn unlock() -> Result<(), HelperError> {
    let journal = Journal::default();
    let _held = take_lock_file(&journal)?;
    let Some(state) = journal.read().map_err(StartError::ReadState)? else {
        return Ok(());
    };
    let problems = lock::undo(Os::CURRENT, &mut RealSystem, &journal, &state);
    if problems.is_empty() {
        Ok(())
    } else {
        Err(HelperError::NotUndone(problems))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    #[test]
    fn only_a_private_socket_of_the_user_is_trusted() {
        let tmp = tempfile::tempdir().unwrap();
        let uid = fs::metadata(tmp.path()).unwrap().uid();
        let mode = |mode| {
            fs::set_permissions(tmp.path(), fs::Permissions::from_mode(mode)).unwrap();
        };
        let socket = tmp.path().join("s");
        let _listener = UnixListener::bind(&socket).unwrap();
        mode(0o700);
        check_socket(&socket, uid).unwrap();
        assert!(check_socket(&socket, uid + 1).is_err());
        assert!(check_socket(&tmp.path().join("missing"), uid).is_err());
        let file = tmp.path().join("file");
        fs::write(&file, "").unwrap();
        assert!(check_socket(&file, uid).is_err());
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&socket, &link).unwrap();
        assert!(check_socket(&link, uid).is_err());
        mode(0o755);
        assert!(check_socket(&socket, uid).is_err());
    }

    #[test]
    fn the_helper_refuses_to_run_without_root() {
        if !geteuid().is_root() {
            assert!(run(&["--unlock".into()]).is_err());
        }
    }
}
