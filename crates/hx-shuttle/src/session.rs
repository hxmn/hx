//! Runs the tunnel from the first connection to the end.

use std::io;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hx_shuttle_root::policy::Policy;
use ipnet::Ipv4Net;
use tokio::process::Child;
use tokio::sync::{mpsc, watch};

use crate::fast_path::FastPathPort;
use crate::link::{self, LinkError, LinkSettings};
use crate::net::{stack, tun::Tun};
use crate::root_helper::{self, StartError, StopError};
use crate::ssh::Destination;
use crate::statistics::{Counters, LatencyTotals};
use crate::transport::Transport;
use crate::watchdog::Health;
use keep::{Session, StopReason, Surroundings};

mod keep;
mod paths;

/// Why the tunnel did not start.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// There is no connection to the server.
    #[error(transparent)]
    Link(#[from] LinkError),
    /// The lock is off: it could not be taken.
    #[error(transparent)]
    Lock(#[from] StartError),
    /// The device that the root helper opened does not work.
    #[error("cannot use the TUN device")]
    Device(#[source] io::Error),
    /// The start failed and the lock may still be on.
    #[error(transparent)]
    Stop(#[from] StopError),
}

/// The command of `--exec` did not start.
#[derive(Debug, thiserror::Error)]
#[error("cannot run sh")]
pub struct CommandError(#[from] io::Error);

/// What a session needs to know.
pub struct SessionOptions {
    /// How to reach the server.
    pub server: LinkSettings,
    /// Decides what may leave, and whether a dead connection restores the
    /// network.
    pub policy: Policy,
    /// Run when the connection dies.
    pub exec: Option<String>,
    /// Whether that command may write to the terminal.
    pub exec_output: bool,
    /// The fast path next to ssh.
    pub fast_path: FastPathPort,
    /// ssh and sudo may ask.
    pub interactive: bool,
    /// Shared with whoever shows them.
    pub counters: Arc<Counters>,
}

/// What the user can ask for while the session runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionCommand {
    /// End the session.
    Quit,
    /// Connect again at once, with an ssh that may ask for a password.
    Login,
}

/// What happens, as it happens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEvent {
    /// Trying to reach the server for the first time.
    Connecting,
    /// The server helper runs.
    Connected,
    /// The lock is on.
    Locked {
        /// The local networks that stay reachable.
        local: Vec<Ipv4Net>,
        /// What does not work, though the lock is on.
        notes: Vec<String>,
    },
    /// How well the server answers has changed.
    Health(Health),
    /// A ping took this long on this way.
    Latency(Transport, Duration),
    /// A ping over QUIC got no answer.
    PingLost,
    /// New connections go this way from now on.
    Using {
        /// The way that new connections take.
        via: Transport,
        /// Why it is this one now.
        why: String,
    },
    /// There is no fast path. Said once.
    NoFastPath(String),
    /// The connection is dead.
    Lost(String),
    /// The next attempt starts after this pause.
    Retrying(Duration),
    /// The server was not reached; the text says why.
    AttemptFailed(String),
    /// ssh may ask now, until `AttemptFailed` or `Reconnected`.
    LoggingIn,
    /// The tunnel works again.
    Reconnected,
    /// Other local networks are reachable now.
    LocalNetworks(Vec<Ipv4Net>),
    /// The filter was gone and is back.
    Relocked(String),
    /// The filter is gone.
    Unlocked(String),
    /// Nobody watches the filter any more.
    RootGone,
    /// Asked to stop; undoing the lock.
    Quitting,
    /// Everything is undone.
    Restored,
    /// The command of `--exec` could not be started; the text says why.
    CommandFailed(String),
}

/// How a session ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ending {
    /// Asked to stop; the network is as before.
    Quit,
    /// The connection died and the network was restored.
    Dead(String),
    /// Something is not as it should be; the message says what is left.
    Broken(String),
}

/// The session as a whole.
#[derive(Debug)]
pub struct SessionReport {
    /// How it ended.
    pub ending: Ending,
    /// How long it lasted.
    pub duration: Duration,
    /// What went through it.
    pub counters: Arc<Counters>,
    /// Over ssh.
    pub ssh_latency: LatencyTotals,
    /// Over the fast path.
    pub quic_latency: LatencyTotals,
    /// How often the connection died.
    pub outages: u32,
}

/// Runs until told to quit, or until the connection is given up. An error
/// means that nothing was locked.
///
/// # Errors
///
/// Fails when the server cannot be reached or the lock cannot be taken.
pub async fn run_session(
    mut options: SessionOptions,
    events: mpsc::UnboundedSender<SessionEvent>,
    mut commands: mpsc::UnboundedReceiver<SessionCommand>,
) -> Result<SessionReport, SessionError> {
    let start = Instant::now();
    let (ping_sender, pings) = mpsc::unbounded_channel();
    let mut report = SessionReport {
        ending: Ending::Quit,
        duration: Duration::ZERO,
        counters: Arc::clone(&options.counters),
        ssh_latency: LatencyTotals::default(),
        quic_latency: LatencyTotals::default(),
        outages: 0,
    };
    let _ = events.send(SessionEvent::Connecting);
    let link = tokio::select! {
        link = link::connect(&mut options.server, None, !options.interactive, ping_sender.clone()) => link?,
        () = wait_for_quit(&mut commands) => return Ok(report),
    };
    let _ = events.send(SessionEvent::Connected);

    let host = options.server.destination.to_string();
    let (root, locked) = root_helper::lock(
        &options.server.hx,
        host,
        options.policy.clone(),
        options.interactive,
    )
    .await?;
    let (link_sender, link_receiver) = watch::channel(Some(link.mux.clone()));
    let tun = match Tun::new(locked.device) {
        Ok(tun) => tun,
        Err(err) => {
            root.stop().await?;
            return Err(SessionError::Device(err));
        }
    };
    let stack = tokio::spawn(stack::run_stack(
        tun,
        options.server.address,
        link_receiver,
        Arc::clone(&report.counters),
    ));
    let _ = events.send(SessionEvent::Locked {
        local: locked.local,
        notes: locked.notes,
    });

    let mut session = Session {
        options,
        surroundings: Surroundings {
            root,
            root_gone: false,
            requested_port: None,
            commands,
            stack,
            events,
        },
        tun: locked.tun,
        link: link_sender,
        ping_sender,
        pings,
        ssh_latency: LatencyTotals::default(),
        quic_latency: LatencyTotals::default(),
        outages: 0,
        no_path_reported: false,
    };
    let end = session.keep_connected(link).await;
    let Session {
        options,
        surroundings: around,
        ssh_latency: latency,
        quic_latency: fast_latency,
        outages,
        link,
        ..
    } = session;
    drop(link);
    report.ssh_latency = latency;
    report.quic_latency = fast_latency;
    report.outages = outages;
    report.ending = end_session(end, around, options.policy.restore).await;
    report.duration = start.elapsed();
    Ok(report)
}

async fn end_session(reason: StopReason, surroundings: Surroundings, restore: bool) -> Ending {
    let Surroundings {
        root,
        stack,
        events,
        ..
    } = surroundings;
    match reason {
        // Without a goodbye the helper keeps the lock or restores: docs/adrs/ADR-0009-shuttle-tunnel-and-lock.md
        StopReason::DeviceFailed(why) => {
            let state = if restore {
                "the network is restored"
            } else {
                "the machine stays locked: run hx shuttle --unlock"
            };
            Ending::Broken(format!("the TUN device failed: {why}; {state}"))
        }
        StopReason::Quit => {
            let _ = events.send(SessionEvent::Quitting);
            match root.stop().await {
                Ok(()) => Ending::Quit,
                Err(why) => Ending::Broken(why.to_string()),
            }
        }
        StopReason::GiveUp(reason) => match root.stop().await {
            Ok(()) => {
                stack.abort();
                let _ = events.send(SessionEvent::Restored);
                Ending::Dead(reason)
            }
            Err(why) => Ending::Broken(why.to_string()),
        },
    }
}

async fn wait_for_quit(commands: &mut mpsc::UnboundedReceiver<SessionCommand>) {
    while let Some(command) = commands.recv().await {
        if command == SessionCommand::Quit {
            return;
        }
    }
    std::future::pending::<()>().await;
}

/// Starts the command of `--exec` as the user. It does not wait for its end.
///
/// # Errors
///
/// Fails when there is no `sh`.
pub fn start_command(
    command: &str,
    host: &Destination,
    reason: &str,
    output: bool,
) -> Result<Child, CommandError> {
    let stdio = || {
        if output {
            Stdio::inherit()
        } else {
            Stdio::null()
        }
    };
    let child = tokio::process::Command::new("sh")
        .arg("-c")
        .arg(command)
        .env("HX_SHUTTLE_HOST", host.to_string())
        .env("HX_SHUTTLE_REASON", reason)
        .stdin(Stdio::null())
        .stdout(stdio())
        .stderr(stdio())
        .spawn()?;
    Ok(child)
}
