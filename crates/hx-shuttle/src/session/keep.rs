//! Keeps the connection up for as long as the session lasts.

use std::time::Duration;

use hx_shuttle_root::ipc::Notice;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;

use super::paths::Paths;
use super::{Command, Event, Options, start_command};
use crate::choice::Transport;
use crate::fast::{Fast, FastEvent};
use crate::link::{self, Link};
use crate::mux::Mux;
use crate::root::Root;
use crate::state::{Health, Pauses, Reaction, Watchdog};
use crate::stats::Latency;

/// How often the watchdog looks.
const LOOK_EVERY: Duration = Duration::from_millis(500);

/// Why the session ends.
pub enum End {
    Quit,
    /// The connection is dead and `--restore` was given.
    GiveUp(String),
    DeviceFailed(String),
}

/// What interrupts the work on the connection.
enum Step {
    End(End),
    /// The user wants a new connection.
    Login,
}

pub struct Session {
    pub options: Options,
    pub around: Surroundings,
    pub tun: String,
    pub link: watch::Sender<Option<Mux>>,
    pub ping_sender: mpsc::UnboundedSender<Duration>,
    pub pings: mpsc::UnboundedReceiver<Duration>,
    pub latency: Latency,
    pub fast_latency: Latency,
    pub outages: u32,
    /// The user knows that there is no fast path.
    pub fast_path_missed: bool,
}

impl Session {
    fn tell(&self, event: Event) {
        // Whoever listened may be gone; the tunnel goes on.
        let _ = self.around.events.send(event);
    }

    /// Watches the connection and replaces it when it dies.
    pub async fn keep_up(&mut self, mut link: Link) -> End {
        loop {
            let lost = match self.watch(link).await {
                Ok(reason) => Some(reason),
                Err(Step::Login) => None,
                Err(Step::End(end)) => return end,
            };
            // Resets every open connection, and refuses new ones.
            self.link.send_replace(None);
            let login = lost.is_none();
            if let Some(reason) = lost {
                self.outages += 1;
                self.tell(Event::Lost(reason.clone()));
                if Reaction::new(self.options.policy.restore) == Reaction::Restore {
                    return End::GiveUp(reason);
                }
                self.run_command(&reason);
            }
            link = match self.reconnect(login).await {
                Ok(link) => link,
                Err(end) => return end,
            };
            self.link.send_replace(Some(link.mux.clone()));
            self.tell(Event::Reconnected);
        }
    }

    fn run_command(&self, reason: &str) {
        let Options {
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
            self.tell(Event::CommandFailed(err));
        }
    }

    /// Returns why the connection is dead.
    async fn watch(&mut self, link: Link) -> Result<String, Step> {
        let fast = self.options.fast;
        let server = *self.options.server.address.ip();
        let paths = Paths::new(link.mux.clone(), fast, server, &self.tun);
        let result = self.watch_paths(link, paths).await;
        if fast != Fast::Off && !matches!(result, Err(Step::End(_))) {
            // The next connection asks for its own port. Without the helper
            // the port stays open, to the server only.
            let _ = self.around.root.fast_path(None);
        }
        result
    }

    async fn watch_paths(&mut self, mut link: Link, mut paths: Paths) -> Result<String, Step> {
        let mut watchdog = Watchdog::new(self.options.server.dead_after);
        let mut looks = tokio::time::interval(LOOK_EVERY);
        loop {
            tokio::select! {
                reason = link.ended() => return Ok(reason),
                _ = looks.tick() => match watchdog.look(link.silence()) {
                    Some(Health::Dead) => {
                        let silence = link.silence().as_secs();
                        return Ok(format!("no answer for {silence} seconds"));
                    }
                    Some(health) => self.tell(Event::Health(health)),
                    None => {}
                },
                Some(latency) = self.pings.recv() => {
                    self.latency.add(latency);
                    self.measured(&mut paths, Transport::Ssh, latency);
                }
                event = paths.event() => self.fast_path(&mut paths, event),
                step = self.around.step() => return Err(step),
            }
        }
    }

    fn measured(&self, paths: &mut Paths, via: Transport, latency: Duration) {
        self.tell(Event::Latency(via, latency));
        let change = paths.latency(via, latency);
        let why = match &change {
            Some((Transport::Ssh, _)) => "QUIC has become slow",
            _ => "it answers quickly",
        };
        self.switch(change, why);
    }

    fn fast_path(&mut self, paths: &mut Paths, event: FastEvent) {
        match event {
            FastEvent::Open(port, opened) => {
                // Without the helper nobody answers, and dropping `opened`
                // says so.
                if self.around.root.fast_path(Some(port)).is_ok() {
                    self.around.opening = Some((port, opened));
                }
            }
            FastEvent::Up(mux) => paths.quic_is_up(mux),
            FastEvent::Latency(latency) => {
                self.fast_latency.add(latency);
                self.measured(paths, Transport::Quic, latency);
            }
            FastEvent::PingLost => self.tell(Event::PingLost),
            FastEvent::Down(why) => self.switch(paths.quic_died(), &why),
            FastEvent::Unavailable(why) => {
                if !std::mem::replace(&mut self.fast_path_missed, true) {
                    self.tell(Event::NoFastPath(why));
                }
            }
        }
    }

    /// Sends new connections another way. The open ones stay where they are.
    fn switch(&self, change: Option<(Transport, Mux)>, why: &str) {
        if let Some((via, mux)) = change {
            self.link.send_replace(Some(mux));
            let why = why.to_string();
            self.tell(Event::Using { via, why });
        }
    }

    /// Tries until it succeeds. With `login`, the first attempt starts at
    /// once and ssh may ask.
    async fn reconnect(&mut self, mut login: bool) -> Result<Link, End> {
        let mut pauses = Pauses::default();
        loop {
            if !login && let Some(pause) = pauses.next() {
                self.tell(Event::Retrying(pause));
                tokio::select! {
                    () = tokio::time::sleep(pause) => {}
                    step = self.around.step() => match step {
                        Step::Login => login = true,
                        Step::End(end) => return Err(end),
                    }
                }
            }
            if login {
                self.tell(Event::LoggingIn);
            }
            let batch = !std::mem::take(&mut login);
            let pings = self.ping_sender.clone();
            let server = &mut self.options.server;
            let result = tokio::select! {
                link = link::connect(server, Some(&self.tun), batch, pings) => link,
                step = self.around.step() => match step {
                    Step::Login => {
                        login = true;
                        continue;
                    }
                    Step::End(end) => return Err(end),
                }
            };
            match result {
                Ok(link) => return Ok(link),
                Err(err) => self.tell(Event::AttemptFailed(err)),
            }
        }
    }
}

/// What can happen at any time besides the connection itself.
pub struct Surroundings {
    pub root: Root,
    pub root_gone: bool,
    /// The port the helper was asked to open, and who waits for it.
    pub opening: Option<(u16, oneshot::Sender<bool>)>,
    pub commands: mpsc::UnboundedReceiver<Command>,
    pub stack: JoinHandle<std::io::Result<()>>,
    pub events: mpsc::UnboundedSender<Event>,
}

impl Surroundings {
    /// Waits for a reason to act. Passes on what the root helper reports.
    async fn step(&mut self) -> Step {
        loop {
            tokio::select! {
                Some(command) = self.commands.recv() => return match command {
                    Command::Quit => Step::End(End::Quit),
                    Command::Login => Step::Login,
                },
                result = &mut self.stack => {
                    let why = match result {
                        Ok(Ok(())) => "it was closed".to_string(),
                        Ok(Err(err)) => err.to_string(),
                        Err(err) => err.to_string(),
                    };
                    return Step::End(End::DeviceFailed(why));
                }
                notice = self.root.notice(), if !self.root_gone => {
                    let event = match notice {
                        Some(Notice::FastPath(result)) => {
                            self.opened(&result);
                            continue;
                        }
                        Some(Notice::Local(local)) => Event::LocalNetworks(local),
                        Some(Notice::Relocked(why)) => Event::Relocked(why),
                        Some(Notice::Unlocked(why)) => Event::Unlocked(why),
                        Some(_) => continue,
                        None => {
                            self.root_gone = true;
                            Event::RootGone
                        }
                    };
                    let _ = self.events.send(event);
                }
            }
        }
    }

    /// Passes the helper's answer on to the fast path that waits for it.
    fn opened(&mut self, result: &Result<Option<u16>, String>) {
        let port = result.as_ref().ok().copied().flatten();
        if let Some((wanted, opened)) = self.opening.take() {
            if port == Some(wanted) || result.is_err() {
                // The fast path may be gone by now.
                let _ = opened.send(port == Some(wanted));
            } else {
                // An older request was answered.
                self.opening = Some((wanted, opened));
            }
        }
    }
}
