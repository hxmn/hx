//! Keeps the lock while hx runs, and after it has died.

use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use ipnet::Ipv4Net;

use crate::ipc::{self, Notice, Reader, Request, error_text};
use crate::lock::{Check, Lock, Os};
use crate::network;
use crate::policy::{Openings, Policy};
use crate::system::{RealSystem, tool_command};

const CHECK_INTERVAL: Duration = Duration::from_secs(5);

// A change of network comes as a burst of messages: docs/specs/SPEC-0004-macos.md
const SETTLE_TIME: Duration = Duration::from_millis(300);

enum WatchEvent {
    Network,
    Request(Request),
    Closed,
}

fn read_requests(mut reader: Reader, events: &Sender<WatchEvent>) {
    while let Ok(Some(request)) = reader.receive() {
        if events.send(WatchEvent::Request(request)).is_err() {
            return;
        }
    }
    let _ = events.send(WatchEvent::Closed);
}

fn watch_network(events: Sender<WatchEvent>) -> Option<Child> {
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
            if events.send(WatchEvent::Network).is_err() {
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
    keep_lock(lock, &queue, stream, policy, tun);
    if let Some(monitor) = &mut monitor {
        let _ = monitor.kill();
        let _ = monitor.wait();
    }
}

fn keep_lock(
    lock: &mut Lock<RealSystem>,
    queue: &Receiver<WatchEvent>,
    stream: &UnixStream,
    policy: &Policy,
    tun: &str,
) {
    let tell = |notice: Notice| {
        let _ = ipc::send(stream, &notice, None);
    };
    let mut broken = false;
    let mut next_check = Instant::now() + CHECK_INTERVAL;
    loop {
        let wait = next_check.saturating_duration_since(Instant::now());
        match queue.recv_timeout(wait) {
            Ok(WatchEvent::Network) => next_check = next_check.min(Instant::now() + SETTLE_TIME),
            Ok(WatchEvent::Request(Request::Start { .. })) => {}
            Ok(WatchEvent::Request(Request::FastPath(port))) => {
                let opened = lock.open_fast_path(port).map(|()| port);
                tell(Notice::FastPath(opened.map_err(|err| error_text(&err))));
            }
            Ok(WatchEvent::Request(Request::Stop)) => {
                let problems = lock.undo();
                let texts = problems.iter().map(|problem| error_text(problem));
                tell(Notice::Stopped(texts.collect()));
                return;
            }
            Ok(WatchEvent::Closed) if policy.restore => {
                lock.undo();
                return;
            }
            Ok(WatchEvent::Closed) => {
                let _ = lock.open_fast_path(None);
                let _ = lock.mark_orphaned();
            }
            Err(RecvTimeoutError::Timeout) => {
                match lock.check_filter() {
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
                next_check = Instant::now() + CHECK_INTERVAL;
            }
            Err(RecvTimeoutError::Disconnected) => {
                thread::sleep(wait);
                lock.check_filter();
                next_check = Instant::now() + CHECK_INTERVAL;
            }
        }
    }
}

fn follow_network(lock: &mut Lock<RealSystem>, policy: &Policy, tun: &str) -> Option<Vec<Ipv4Net>> {
    let (mut addresses, _) = network::read_network(&mut RealSystem).ok()?;
    addresses.retain(|address| address.interface != tun);
    let openings = Openings::new(policy, &network::connected_networks(&addresses));
    let changed = lock.update_openings(openings).ok()?;
    changed.then(|| lock.openings().local.clone())
}
