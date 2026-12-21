//! The ways to the server of one ssh connection, and which one is used.

use std::time::Instant;

use crate::choice::{Choice, Transport};
use crate::fast::{Fast, FastEvent, FastPath};
use crate::mux::Mux;

pub struct Paths {
    ssh: Mux,
    fast: Option<FastPath>,
    quic: Option<Mux>,
    choice: Choice,
    start: Instant,
}

impl Paths {
    pub fn new(ssh: Mux, fast: Fast, server: std::net::Ipv4Addr, tun: &str) -> Self {
        let port = match fast {
            Fast::Off => None,
            Fast::AnyPort => Some(0),
            Fast::Port(port) => Some(port),
        };
        Self {
            fast: port.map(|port| FastPath::start(ssh.clone(), server, tun.to_string(), port)),
            ssh,
            quic: None,
            choice: Choice::default(),
            start: Instant::now(),
        }
    }

    /// What happens on the fast path. Never returns without one.
    pub async fn event(&mut self) -> FastEvent {
        match &mut self.fast {
            Some(fast) => fast.event().await,
            None => std::future::pending().await,
        }
    }

    pub fn quic_is_up(&mut self, mux: Mux) {
        self.quic = Some(mux);
    }

    /// Returns the way for new connections if it has changed.
    pub fn quic_died(&mut self) -> Option<(Transport, Mux)> {
        let change = self.choice.quic_died();
        self.quic = None;
        self.chosen(change)
    }

    /// Adds a measurement. Returns the way for new connections if it has
    /// changed.
    pub fn latency(
        &mut self,
        via: Transport,
        latency: std::time::Duration,
    ) -> Option<(Transport, Mux)> {
        let change = self.choice.add(self.start.elapsed(), via, latency);
        self.chosen(change)
    }

    fn chosen(&self, change: Option<Transport>) -> Option<(Transport, Mux)> {
        let mux = match change? {
            Transport::Ssh => self.ssh.clone(),
            Transport::Quic => self.quic.clone()?,
        };
        Some((change?, mux))
    }
}
