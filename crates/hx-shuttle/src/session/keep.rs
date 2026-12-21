//! Keeps the connection up for as long as the session lasts.

use std::time::Duration;

use hx_shuttle_root::ipc::Notice;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;

use super::{Event, Options, run_command};
use crate::link::{self, Link};
use crate::mux::Mux;
use crate::root::Root;
use crate::state::{Health, Pauses, Reaction, Watchdog};
use crate::stats::Latency;

/// How often the watchdog looks.
const LOOK_EVERY: Duration = Duration::from_millis(500);

/// Why the session ends.
pub enum Step {
    Quit,
    /// The connection is dead and `--restore` was given.
    GiveUp(String),
    DeviceFailed(String),
}

pub struct Session {
    pub options: Options,
    pub around: Surroundings,
    pub tun: String,
    pub link: watch::Sender<Option<Mux>>,
    pub ping_sender: mpsc::UnboundedSender<Duration>,
    pub pings: mpsc::UnboundedReceiver<Duration>,
    pub latency: Latency,
    pub outages: u32,
}

impl Session {
    fn tell(&self, event: Event) {
        // Whoever listened may be gone; the tunnel goes on.
        let _ = self.around.events.send(event);
    }

    /// Watches the connection and replaces it when it dies.
    pub async fn keep_up(&mut self, mut link: Link) -> Step {
        loop {
            let reason = match self.watch(link).await {
                Ok(reason) => reason,
                Err(step) => return step,
            };
            // Resets every open connection, and refuses new ones.
            self.link.send_replace(None);
            self.outages += 1;
            self.tell(Event::Lost(reason.clone()));
            if Reaction::new(self.options.policy.restore) == Reaction::Restore {
                return Step::GiveUp(reason);
            }
            if let Some(command) = &self.options.exec
                && let Err(err) = run_command(command, &self.options, &reason, false).await
            {
                self.tell(Event::CommandFailed(err));
            }
            link = match self.reconnect().await {
                Ok(link) => link,
                Err(step) => return step,
            };
            self.link.send_replace(Some(link.mux.clone()));
            self.tell(Event::Reconnected);
        }
    }

    /// Returns why the connection is dead.
    async fn watch(&mut self, mut link: Link) -> Result<String, Step> {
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
                    self.tell(Event::Latency(latency));
                }
                step = self.around.step() => return Err(step),
            }
        }
    }

    async fn reconnect(&mut self) -> Result<Link, Step> {
        for pause in Pauses::default() {
            self.tell(Event::Retrying(pause));
            tokio::select! {
                () = tokio::time::sleep(pause) => {}
                step = self.around.step() => return Err(step),
            }
            let pings = self.ping_sender.clone();
            let server = &mut self.options.server;
            let result = tokio::select! {
                link = link::connect(server, Some(&self.tun), true, pings) => link,
                step = self.around.step() => return Err(step),
            };
            match result {
                Ok(link) => return Ok(link),
                Err(err) => self.tell(Event::AttemptFailed(err)),
            }
        }
        unreachable!("the pauses never end")
    }
}

/// What can happen at any time besides the connection itself.
pub struct Surroundings {
    pub root: Root,
    pub root_gone: bool,
    pub quit: oneshot::Receiver<()>,
    pub stack: JoinHandle<std::io::Result<()>>,
    pub events: mpsc::UnboundedSender<Event>,
}

impl Surroundings {
    /// Waits for a reason to end. Passes on what the root helper reports.
    async fn step(&mut self) -> Step {
        loop {
            tokio::select! {
                _ = &mut self.quit => return Step::Quit,
                result = &mut self.stack => {
                    let why = match result {
                        Ok(Ok(())) => "it was closed".to_string(),
                        Ok(Err(err)) => err.to_string(),
                        Err(err) => err.to_string(),
                    };
                    return Step::DeviceFailed(why);
                }
                notice = self.root.notice(), if !self.root_gone => {
                    let event = match notice {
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
}
