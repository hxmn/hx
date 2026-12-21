//! Keeps the lock while hx runs, and after it has died.

use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use ipnet::Ipv4Net;

use crate::ipc::{self, Notice, Reader, Request};
use crate::lock::{Check, Lock, Os};
use crate::network;
use crate::policy::{Openings, Policy};
use crate::system::{RealSystem, tool_command};

/// How often the filter is looked at.
const CHECK_EVERY: Duration = Duration::from_secs(5);

/// A network change comes as a burst of messages; act when it is over.
const SETTLE: Duration = Duration::from_millis(300);

enum Event {
    /// The network may have changed.
    Network,
    Request(Request),
    /// hx is gone.
    Closed,
}

fn read_requests(mut reader: Reader, events: &Sender<Event>) {
    while let Ok(Some(request)) = reader.receive() {
        if events.send(Event::Request(request)).is_err() {
            return;
        }
    }
    let _ = events.send(Event::Closed);
}

/// Reports every line that the system's network monitor prints. Without it,
/// changes are noticed at the next check.
fn watch_network(events: Sender<Event>) -> Option<Child> {
    let (tool, args): (&str, &[&str]) = match Os::CURRENT {
        Os::Linux => ("ip", &["monitor", "link", "address", "route"]),
        Os::MacOs => ("route", &["-n", "monitor"]),
    };
    let mut child = tool_command(tool)
        .ok()?
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let lines = BufReader::new(child.stdout.take()?).lines();
    thread::spawn(move || {
        for _ in lines.map_while(Result::ok) {
            if events.send(Event::Network).is_err() {
                return;
            }
        }
    });
    Some(child)
}

/// Keeps the lock until hx says stop, or dies with `restore` set. `reader`
/// brings the requests of hx, and `stream` takes the notices for it.
pub fn watch(
    lock: &mut Lock<RealSystem>,
    reader: Reader,
    stream: &UnixStream,
    policy: &Policy,
    tun: &str,
) {
    let (events, queue) = channel();
    let requests = events.clone();
    thread::spawn(move || read_requests(reader, &requests));
    let mut monitor = watch_network(events);
    keep(lock, &queue, stream, policy, tun);
    if let Some(monitor) = &mut monitor {
        let _ = monitor.kill();
        let _ = monitor.wait();
    }
}

fn keep(
    lock: &mut Lock<RealSystem>,
    queue: &Receiver<Event>,
    stream: &UnixStream,
    policy: &Policy,
    tun: &str,
) {
    // hx may be gone already; the lock matters more than telling it.
    let tell = |notice: Notice| {
        let _ = ipc::send(stream, &notice, None);
    };
    let mut broken = false;
    let mut next_check = Instant::now() + CHECK_EVERY;
    loop {
        let wait = next_check.saturating_duration_since(Instant::now());
        match queue.recv_timeout(wait) {
            Ok(Event::Network) => next_check = next_check.min(Instant::now() + SETTLE),
            Ok(Event::Request(Request::Start { .. })) => {}
            Ok(Event::Request(Request::FastPath(port))) => {
                tell(Notice::FastPath(lock.fast_path(port).map(|()| port)));
            }
            Ok(Event::Request(Request::Stop)) => {
                tell(Notice::Stopped(lock.undo()));
                return;
            }
            Ok(Event::Closed) if policy.restore => {
                lock.undo();
                return;
            }
            Ok(Event::Closed) => {
                // Nobody is left to use it. A failure shows up below.
                let _ = lock.fast_path(None);
                // Without the note, a new run believes that hx is alive, and
                // `--unlock` has to wait for the next try.
                let _ = lock.orphan();
            }
            Err(RecvTimeoutError::Timeout) => {
                match lock.check() {
                    Check::Intact if !broken => {}
                    Check::Intact => {
                        broken = false;
                        tell(Notice::Relocked("the filter is back".into()));
                    }
                    Check::Relocked(why) => {
                        broken = false;
                        tell(Notice::Relocked(why));
                    }
                    Check::Broken(why) => {
                        if !broken {
                            tell(Notice::Unlocked(why));
                        }
                        broken = true;
                    }
                }
                if let Some(local) = follow_network(lock, policy, tun) {
                    tell(Notice::Local(local));
                }
                next_check = Instant::now() + CHECK_EVERY;
            }
            // The monitor and the reader are gone; go on with the checks.
            Err(RecvTimeoutError::Disconnected) => {
                thread::sleep(wait);
                lock.check();
                next_check = Instant::now() + CHECK_EVERY;
            }
        }
    }
}

/// Adapts the openings to the present network. Returns the local networks if
/// they have changed. A failure shows up at the next check of the filter.
fn follow_network(lock: &mut Lock<RealSystem>, policy: &Policy, tun: &str) -> Option<Vec<Ipv4Net>> {
    let (mut addresses, _) = network::look(&mut RealSystem).ok()?;
    addresses.retain(|address| address.interface != tun);
    let openings = Openings::new(policy, &network::connected(&addresses));
    let changed = lock.update(openings).ok()?;
    changed.then(|| lock.local().local.clone())
}
