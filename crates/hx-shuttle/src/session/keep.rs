use std::time::Duration;

use hx_shuttle_root::ipc::{Notice, error_text};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;

use super::paths::Paths;
use super::{SessionCommand, SessionEvent, SessionOptions, start_command};
use crate::fast_path::{FastEvent, FastPathPort};
use crate::link::{self, Link};
use crate::mux::Mux;
use crate::root_helper::RootHelper;
use crate::statistics::LatencyTotals;
use crate::transport::Transport;
use crate::watchdog::{Health, Reaction, RetryPauses, Watchdog};

const CHECK_INTERVAL: Duration = Duration::from_millis(500);

/// Why the session ends.
pub enum StopReason {
    Quit,
    /// The connection is dead and `--restore` was given.
    GiveUp(String),
    DeviceFailed(String),
}

enum Interruption {
    Stop(StopReason),
    Login,
}

pub struct Session {
    pub options: SessionOptions,
    pub surroundings: Surroundings,
    pub tun: String,
    pub link: watch::Sender<Option<Mux>>,
    pub ping_sender: mpsc::UnboundedSender<Duration>,
    pub pings: mpsc::UnboundedReceiver<Duration>,
    pub ssh_latency: LatencyTotals,
    pub quic_latency: LatencyTotals,
    pub outages: u32,
    /// The user knows that there is no fast path.
    pub no_path_reported: bool,
}

impl Session {
    fn send_event(&self, event: SessionEvent) {
        let _ = self.surroundings.events.send(event);
    }

    /// Watches the connection and replaces it when it dies.
    pub async fn keep_connected(&mut self, mut link: Link) -> StopReason {
        loop {
            let lost = match self.watch_link(link).await {
                Ok(reason) => Some(reason),
                Err(Interruption::Login) => None,
                Err(Interruption::Stop(end)) => return end,
            };
            self.link.send_replace(None);
            let login = lost.is_none();
            if let Some(reason) = lost {
                self.outages += 1;
                self.send_event(SessionEvent::Lost(reason.clone()));
                if Reaction::new(self.options.policy.restore) == Reaction::Restore {
                    return StopReason::GiveUp(reason);
                }
                self.run_command(&reason);
            }
            link = match self.reconnect(login).await {
                Ok(link) => link,
                Err(end) => return end,
            };
            self.link.send_replace(Some(link.mux.clone()));
            self.send_event(SessionEvent::Reconnected);
        }
    }

    fn run_command(&self, reason: &str) {
        let SessionOptions {
            exec: Some(command),
            server,
            exec_output,
            ..
        } = &self.options
        else {
            return;
        };
        let started = start_command(command, &server.destination, reason, *exec_output);
        if let Err(err) = started {
            self.send_event(SessionEvent::CommandFailed(error_text(&err)));
        }
    }

    async fn watch_link(&mut self, link: Link) -> Result<String, Interruption> {
        let fast = self.options.fast_path;
        let server = *self.options.server.address.ip();
        let paths = Paths::new(link.mux.clone(), fast, server, &self.tun);
        let result = self.watch_paths(link, paths).await;
        if fast != FastPathPort::Off && !matches!(result, Err(Interruption::Stop(_))) {
            let _ = self.surroundings.root.request_fast_path(None);
        }
        result
    }

    async fn watch_paths(
        &mut self,
        mut link: Link,
        mut paths: Paths,
    ) -> Result<String, Interruption> {
        let mut watchdog = Watchdog::new(self.options.server.dead_after);
        let mut looks = tokio::time::interval(CHECK_INTERVAL);
        loop {
            tokio::select! {
                reason = link.wait_for_end() => return Ok(reason),
                _ = looks.tick() => match watchdog.check(link.silence()) {
                    Some(Health::Dead) => {
                        let silence = link.silence().as_secs();
                        return Ok(format!("no answer for {silence} seconds"));
                    }
                    Some(health) => self.send_event(SessionEvent::Health(health)),
                    None => {}
                },
                Some(latency) = self.pings.recv() => {
                    self.ssh_latency.add(latency);
                    self.on_latency(&mut paths, Transport::Ssh, latency);
                }
                event = paths.next_event() => self.on_fast_event(&mut paths, event),
                step = self.surroundings.next_interruption() => return Err(step),
            }
        }
    }

    fn on_latency(&self, paths: &mut Paths, via: Transport, latency: Duration) {
        self.send_event(SessionEvent::Latency(via, latency));
        let change = paths.on_latency(via, latency);
        let why = match &change {
            Some((Transport::Ssh, _)) => "QUIC has become slow",
            _ => "it answers quickly",
        };
        self.switch_transport(change, why);
    }

    fn on_fast_event(&mut self, paths: &mut Paths, event: FastEvent) {
        match event {
            FastEvent::Open(port, opened) => {
                if self.surroundings.root.request_fast_path(Some(port)).is_ok() {
                    self.surroundings.requested_port = Some((port, opened));
                }
            }
            FastEvent::Up(mux) => paths.on_quic_up(mux),
            FastEvent::Latency(latency) => {
                self.quic_latency.add(latency);
                self.on_latency(paths, Transport::Quic, latency);
            }
            FastEvent::PingLost => self.send_event(SessionEvent::PingLost),
            FastEvent::Down(why) => self.switch_transport(paths.on_quic_down(), &why),
            FastEvent::Unavailable(why) => {
                if !std::mem::replace(&mut self.no_path_reported, true) {
                    self.send_event(SessionEvent::NoFastPath(why));
                }
            }
        }
    }

    fn switch_transport(&self, change: Option<(Transport, Mux)>, why: &str) {
        if let Some((via, mux)) = change {
            self.link.send_replace(Some(mux));
            let why = why.to_string();
            self.send_event(SessionEvent::Using { via, why });
        }
    }

    async fn reconnect(&mut self, mut login: bool) -> Result<Link, StopReason> {
        let mut pauses = RetryPauses::default();
        loop {
            if !login && let Some(pause) = pauses.next() {
                self.send_event(SessionEvent::Retrying(pause));
                tokio::select! {
                    () = tokio::time::sleep(pause) => {}
                    step = self.surroundings.next_interruption() => match step {
                        Interruption::Login => login = true,
                        Interruption::Stop(end) => return Err(end),
                    }
                }
            }
            if login {
                self.send_event(SessionEvent::LoggingIn);
            }
            let batch = !std::mem::take(&mut login);
            let pings = self.ping_sender.clone();
            let server = &mut self.options.server;
            let result = tokio::select! {
                link = link::connect(server, Some(&self.tun), batch, pings) => link,
                step = self.surroundings.next_interruption() => match step {
                    Interruption::Login => {
                        login = true;
                        continue;
                    }
                    Interruption::Stop(end) => return Err(end),
                }
            };
            match result {
                Ok(link) => return Ok(link),
                Err(err) => self.send_event(SessionEvent::AttemptFailed(error_text(&err))),
            }
        }
    }
}

/// What can happen at any time besides the connection itself.
pub struct Surroundings {
    pub root: RootHelper,
    pub root_gone: bool,
    /// The port the helper was asked to open, and who waits for it.
    pub requested_port: Option<(u16, oneshot::Sender<bool>)>,
    pub commands: mpsc::UnboundedReceiver<SessionCommand>,
    pub stack: JoinHandle<std::io::Result<()>>,
    pub events: mpsc::UnboundedSender<SessionEvent>,
}

impl Surroundings {
    async fn next_interruption(&mut self) -> Interruption {
        loop {
            tokio::select! {
                Some(command) = self.commands.recv() => return match command {
                    SessionCommand::Quit => Interruption::Stop(StopReason::Quit),
                    SessionCommand::Login => Interruption::Login,
                },
                result = &mut self.stack => {
                    let why = match result {
                        Ok(Ok(())) => "it was closed".to_string(),
                        Ok(Err(err)) => err.to_string(),
                        Err(err) => err.to_string(),
                    };
                    return Interruption::Stop(StopReason::DeviceFailed(why));
                }
                notice = self.root.next_notice(), if !self.root_gone => {
                    let event = match notice {
                        Some(Notice::FastPath(result)) => {
                            self.on_port_opened(&result);
                            continue;
                        }
                        Some(Notice::Local(local)) => SessionEvent::LocalNetworks(local),
                        Some(Notice::Relocked(why)) => SessionEvent::Relocked(why),
                        Some(Notice::Unlocked(why)) => SessionEvent::Unlocked(why),
                        Some(_) => continue,
                        None => {
                            self.root_gone = true;
                            SessionEvent::RootGone
                        }
                    };
                    let _ = self.events.send(event);
                }
            }
        }
    }

    fn on_port_opened(&mut self, result: &Result<Option<u16>, String>) {
        let port = result.as_ref().ok().copied().flatten();
        if let Some((wanted, opened)) = self.requested_port.take() {
            if port == Some(wanted) || result.is_err() {
                let _ = opened.send(port == Some(wanted));
            } else {
                self.requested_port = Some((wanted, opened));
            }
        }
    }
}
