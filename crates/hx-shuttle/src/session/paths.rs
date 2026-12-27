use std::time::Instant;

use crate::fast_path::{FastEvent, FastPath, FastPathPort};
use crate::mux::Mux;
use crate::transport::{Transport, TransportChoice};

pub struct Paths {
    ssh: Mux,
    fast_path: Option<FastPath>,
    quic: Option<Mux>,
    choice: TransportChoice,
    start: Instant,
}

impl Paths {
    pub fn new(ssh: Mux, port: FastPathPort, server: std::net::Ipv4Addr, tun: &str) -> Self {
        let port = match port {
            FastPathPort::Off => None,
            FastPathPort::AnyPort => Some(0),
            FastPathPort::Port(port) => Some(port),
        };
        Self {
            fast_path: port.map(|port| FastPath::start(ssh.clone(), server, tun.to_string(), port)),
            ssh,
            quic: None,
            choice: TransportChoice::default(),
            start: Instant::now(),
        }
    }

    /// What happens on the fast path. Never returns without one.
    pub async fn next_event(&mut self) -> FastEvent {
        match &mut self.fast_path {
            Some(fast) => fast.next_event().await,
            None => std::future::pending().await,
        }
    }

    pub fn on_quic_up(&mut self, mux: Mux) {
        self.quic = Some(mux);
    }

    /// Returns the way for new connections if it has changed.
    pub fn on_quic_down(&mut self) -> Option<(Transport, Mux)> {
        let change = self.choice.on_quic_down();
        self.quic = None;
        self.chosen_mux(change)
    }

    /// Adds a measurement. Returns the way for new connections if it has
    /// changed.
    pub fn on_latency(
        &mut self,
        via: Transport,
        latency: std::time::Duration,
    ) -> Option<(Transport, Mux)> {
        let change = self.choice.on_latency(self.start.elapsed(), via, latency);
        self.chosen_mux(change)
    }

    fn chosen_mux(&self, change: Option<Transport>) -> Option<(Transport, Mux)> {
        let mux = match change? {
            Transport::Ssh => self.ssh.clone(),
            Transport::Quic => self.quic.clone()?,
        };
        Some((change?, mux))
    }
}
