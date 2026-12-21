//! `hx __shuttle-root`: the process that runs as root.
//!
//! `sudo` starts it. It starts itself again in a session of its own and
//! returns once that copy has reached hx. The copy is out of reach of the
//! terminal: Ctrl-C and a closed window go to hx alone, and `sudo` is gone.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use std::{env, process};

use rustix::process::{Pid, Signal, geteuid, kill_process, setsid};
use tun_rs::SyncDevice;

use crate::device;
use crate::ipc::{self, Notice, Reader, Request};
use crate::journal::{Journal, State};
use crate::lock::{self, Lock, Os};
use crate::network;
use crate::policy::{Openings, Policy};
use crate::system::RealSystem;
use crate::watch::watch;

pub const SUBCOMMAND: &str = "__shuttle-root";
pub const UNLOCK: &str = "--unlock";
const DETACHED: &str = "--detached";

/// How long the helper of a crashed run may take to let go.
const HANDOVER: Duration = Duration::from_secs(5);

/// Runs `hx __shuttle-root <args>`.
pub fn run(args: &[OsString]) -> Result<(), String> {
    if !geteuid().is_root() {
        return Err(format!("{SUBCOMMAND} is started by hx shuttle, as root"));
    }
    match args {
        [flag] if flag == UNLOCK => unlock(),
        [flag, socket] if flag == DETACHED => detached(Path::new(socket)),
        [socket] => detach(socket),
        _ => Err(format!("{SUBCOMMAND} is started by hx shuttle")),
    }
}

fn detach(socket: &OsStr) -> Result<(), String> {
    let uid = env::var_os("SUDO_UID").ok_or("SUDO_UID is not set: start hx shuttle instead")?;
    let hx = env::current_exe().map_err(|err| err.to_string())?;
    let mut child = Command::new(hx)
        .args([OsStr::new(SUBCOMMAND), OsStr::new(DETACHED), socket])
        .env_clear()
        .env("SUDO_UID", uid)
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("cannot start the root helper: {err}"))?;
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
    Err(message
        .strip_prefix("error: ")
        .unwrap_or(message)
        .to_string())
}

fn detached(socket: &Path) -> Result<(), String> {
    setsid().map_err(|err| format!("cannot detach: {err}"))?;
    let stream = connect(socket)?;
    // The first copy waits for this line; nobody reads stdout after it.
    writeln!(io::stdout(), "ready").map_err(|err| err.to_string())?;
    serve(&stream);
    Ok(())
}

/// Connects to hx. Only the user who called `sudo` can have made the socket.
fn connect(socket: &Path) -> Result<UnixStream, String> {
    let uid: u32 = env::var("SUDO_UID")
        .ok()
        .and_then(|uid| uid.parse().ok())
        .ok_or("SUDO_UID is not a user id")?;
    check_socket(socket, uid)?;
    let stream = UnixStream::connect(socket).map_err(|err| format!("cannot reach hx: {err}"))?;
    #[cfg(target_os = "linux")]
    {
        let peer = rustix::net::sockopt::socket_peercred(&stream).map_err(|err| err.to_string())?;
        if peer.uid.as_raw() != uid {
            return Err("the socket belongs to another user".into());
        }
    }
    Ok(stream)
}

/// The socket and its directory must belong to the user, and nobody else may
/// enter the directory.
fn check_socket(socket: &Path, uid: u32) -> Result<(), String> {
    let refuse = |what: &str| Err(format!("{}: {what}", socket.display()));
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

/// Talks to hx until everything is undone.
fn serve(stream: &UnixStream) {
    let Ok(clone) = stream.try_clone() else {
        return;
    };
    let mut reader = Reader::new(clone);
    let Ok(Some(Request::Start { host, policy })) = reader.receive() else {
        return;
    };
    let started = start(host, &policy);
    let (mut lock, device, notes, _held) = match started {
        Ok(started) => started,
        Err(message) => {
            let _ = ipc::send(stream, &Notice::Failed(message), None);
            return;
        }
    };
    let locked = Notice::Locked {
        tun: device.1.name.clone(),
        resolver: device.1.resolver,
        local: lock.local().local.clone(),
        notes,
    };
    // If hx died meanwhile, the closed socket says so below.
    let _ = ipc::send(stream, &locked, Some(device.0.as_fd()));
    // From here on only hx holds the device: it goes when hx goes.
    let tun = device.1.name;
    drop(device.0);

    watch(&mut lock, reader, stream, &policy, &tun);
}

type Started = (
    Lock<RealSystem>,
    (SyncDevice, lock::Tunnel),
    Vec<String>,
    File,
);

fn start(host: String, policy: &Policy) -> Result<Started, String> {
    policy.check()?;
    let journal = Journal::default();
    let held = take_over(&journal)?;
    let old = journal
        .read()
        .map_err(|err| format!("cannot read the state file: {err}"))?;
    let mut changes = Vec::new();
    if let Some(old) = old {
        if old.host != host {
            return Err(format!(
                "the machine is locked for {}: run hx shuttle --unlock",
                old.host
            ));
        }
        changes = old.changes;
    }
    let mut system = RealSystem;
    let (addresses, routes) = network::look(&mut system)?;
    let net = network::free_tunnel_net(&addresses, &routes)
        .ok_or("every address for the tunnel is in use")?;
    let (device, tunnel) =
        device::open(net).map_err(|err| format!("cannot open a TUN device: {err}"))?;
    let openings = Openings::new(policy, &network::connected(&addresses));
    let state = State {
        host,
        server: policy.server,
        pid: process::id() as i32,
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

/// Takes the lock file. The helper of a crashed run is told to let go; its
/// filter stays in place meanwhile.
fn take_over(journal: &Journal) -> Result<File, String> {
    let deadline = Instant::now() + HANDOVER;
    let mut told = false;
    loop {
        let failed = |err: io::Error| format!("cannot use {}: {err}", crate::journal::STATE_DIR);
        if let Some(file) = journal.try_lock().map_err(failed)? {
            return Ok(file);
        }
        // The one that holds the lock is alive, so the id is still its own.
        match journal.read().map_err(failed)? {
            Some(state) if state.orphaned => {
                if !told && let Some(pid) = Pid::from_raw(state.pid) {
                    let _ = kill_process(pid, Signal::TERM);
                    told = true;
                }
            }
            Some(_) => return Err("hx shuttle is already running".into()),
            None => {}
        }
        if Instant::now() > deadline {
            return Err("another hx shuttle does not let go of the lock".into());
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// Undoes what a crashed run left behind.
fn unlock() -> Result<(), String> {
    let journal = Journal::default();
    let _held = take_over(&journal)?;
    let state = journal
        .read()
        .map_err(|err| format!("cannot read the state file: {err}"))?;
    let Some(state) = state else {
        return Ok(());
    };
    let problems = lock::undo(Os::CURRENT, &mut RealSystem, &journal, &state);
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("\n"))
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
        assert_eq!(check_socket(&socket, uid), Ok(()));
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
