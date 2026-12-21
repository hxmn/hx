//! Runs the tunnel from the first connection to the end.

use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hx_shuttle_root::policy::Policy;
use ipnet::Ipv4Net;
use tokio::sync::{mpsc, oneshot, watch};

use crate::link::{self, Server};
use crate::net::{stack, tun::Tun};
use crate::root;
use crate::state::Health;
use crate::stats::{Counters, Latency};
use keep::{Session, Step, Surroundings};

mod keep;

pub struct Options {
    pub server: Server,
    /// Decides what may leave, and whether a dead connection restores the
    /// network.
    pub policy: Policy,
    /// Run when the connection dies.
    pub exec: Option<String>,
    /// ssh and sudo may ask.
    pub interactive: bool,
}

/// What happens, as it happens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Connecting,
    Connected,
    Locked {
        local: Vec<Ipv4Net>,
        notes: Vec<String>,
    },
    Health(Health),
    Latency(Duration),
    /// The connection is dead.
    Lost(String),
    /// The next attempt starts after this pause.
    Retrying(Duration),
    AttemptFailed(String),
    Reconnected,
    LocalNetworks(Vec<Ipv4Net>),
    /// The filter was gone and is back.
    Relocked(String),
    /// The filter is gone.
    Unlocked(String),
    /// Nobody watches the filter any more.
    RootGone,
    /// Everything is undone.
    Restored,
    CommandFailed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ending {
    /// Asked to stop; the network is as before.
    Quit,
    /// The connection died and the network was restored.
    Dead(String),
    /// Something is not as it should be; the message says what is left.
    Broken(String),
}

#[derive(Debug)]
pub struct Report {
    pub ending: Ending,
    pub duration: Duration,
    pub counters: Arc<Counters>,
    pub latency: Latency,
    pub outages: u32,
}

/// Runs until `quit` resolves or the connection is given up. An error means
/// that nothing was locked.
pub async fn run(
    mut options: Options,
    events: mpsc::UnboundedSender<Event>,
    mut quit: oneshot::Receiver<()>,
) -> Result<Report, String> {
    let start = Instant::now();
    let (ping_sender, pings) = mpsc::unbounded_channel();
    let mut report = Report {
        ending: Ending::Quit,
        duration: Duration::ZERO,
        counters: Arc::default(),
        latency: Latency::default(),
        outages: 0,
    };
    let _ = events.send(Event::Connecting);
    let link = tokio::select! {
        link = link::connect(&mut options.server, None, !options.interactive, ping_sender.clone()) => link?,
        _ = &mut quit => return Ok(report),
    };
    let _ = events.send(Event::Connected);

    let host = options.server.destination.to_string();
    let (root, locked) = root::lock(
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
            return Err(format!("cannot use the TUN device: {err}"));
        }
    };
    let stack = tokio::spawn(stack::run(
        tun,
        options.server.address,
        link_receiver,
        Arc::clone(&report.counters),
    ));
    let _ = events.send(Event::Locked {
        local: locked.local,
        notes: locked.notes,
    });

    let mut session = Session {
        options,
        around: Surroundings {
            root,
            root_gone: false,
            quit,
            stack,
            events,
        },
        tun: locked.tun,
        link: link_sender,
        ping_sender,
        pings,
        latency: Latency::default(),
        outages: 0,
    };
    let step = session.keep_up(link).await;
    let Session {
        options,
        around,
        latency,
        outages,
        link,
        ..
    } = session;
    let Surroundings {
        root,
        stack,
        events,
        ..
    } = around;
    drop(link);
    report.latency = latency;
    report.outages = outages;
    report.ending = match step {
        // Without a goodbye the helper does what it does after a crash.
        Step::DeviceFailed(why) => {
            let state = if options.policy.restore {
                "the network is restored"
            } else {
                "the machine stays locked: run hx shuttle --unlock"
            };
            Ending::Broken(format!("the TUN device failed: {why}; {state}"))
        }
        Step::Quit => match root.stop().await {
            Ok(()) => Ending::Quit,
            Err(why) => Ending::Broken(why),
        },
        Step::GiveUp(reason) => match root.stop().await {
            Ok(()) => {
                stack.abort();
                let _ = events.send(Event::Restored);
                if let Some(command) = &options.exec
                    && let Err(err) = run_command(command, &options, &reason, true).await
                {
                    let _ = events.send(Event::CommandFailed(err));
                }
                Ending::Dead(reason)
            }
            Err(why) => Ending::Broken(why),
        },
    };
    report.duration = start.elapsed();
    Ok(report)
}

/// Runs the user's command as the user. With `wait`, returns when it ends.
async fn run_command(
    command: &str,
    options: &Options,
    reason: &str,
    wait: bool,
) -> Result<(), String> {
    let mut child = tokio::process::Command::new("sh")
        .arg("-c")
        .arg(command)
        .env("HX_SHUTTLE_HOST", options.server.destination.to_string())
        .env("HX_SHUTTLE_REASON", reason)
        .stdin(Stdio::null())
        .spawn()
        .map_err(|err| format!("cannot run sh: {err}"))?;
    if wait {
        let status = child.wait().await.map_err(|err| err.to_string())?;
        if !status.success() {
            return Err(format!("the command ended with {status}"));
        }
    }
    Ok(())
}
