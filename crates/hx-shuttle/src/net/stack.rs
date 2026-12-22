//! Hands each packet from the TUN device to its connection, or answers it.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::io;
use std::net::SocketAddrV4;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use tokio::sync::{mpsc, watch};

use super::packet::{FlowKey, Verdict, classify};
use super::tun::Tun;
use super::{MTU, dns, flow, reply};
use crate::activity::{Answer, Lookup};
use crate::mux::{MAX_CONNECTIONS, Mux};
use crate::proto::Target;
use crate::stats::Counters;

/// Packets that may wait for one connection; TCP repeats those that do not
/// fit.
const FLOW_QUEUE: usize = 256;

/// Packets that may wait for the TUN device.
const OUT_QUEUE: usize = 1024;

/// DNS queries under way at once.
const MAX_QUERIES: usize = 512;

pub struct Stack {
    server: SocketAddrV4,
    /// The tunnel, or `None` while there is none.
    link: watch::Receiver<Option<Mux>>,
    out: mpsc::Sender<Vec<u8>>,
    counters: Arc<Counters>,
    flows: HashMap<FlowKey, mpsc::Sender<Vec<u8>>>,
    queries: Arc<tokio::sync::Semaphore>,
    /// Makes initial TCP sequence numbers unpredictable.
    random: RandomState,
}

impl Stack {
    /// Packets for programs are sent to `out`.
    pub fn new(
        server: SocketAddrV4,
        link: watch::Receiver<Option<Mux>>,
        out: mpsc::Sender<Vec<u8>>,
        counters: Arc<Counters>,
    ) -> Self {
        Self {
            server,
            link,
            out,
            counters,
            flows: HashMap::new(),
            queries: Arc::new(tokio::sync::Semaphore::new(MAX_QUERIES)),
            random: RandomState::new(),
        }
    }

    /// Handles one packet a program sent.
    pub fn handle(&mut self, packet: &[u8]) {
        match classify(packet, self.server) {
            Verdict::Tcp { key, opens } => self.tcp(key, opens, packet),
            Verdict::ResetTcp => self.answer(reply::tcp_reset(packet)),
            Verdict::Dns {
                program,
                resolver,
                query,
            } => self.dns(program, resolver, query.to_vec()),
            Verdict::RejectUdp => {
                Counters::add(&self.counters.rejected_udp, 1);
                self.answer(reply::port_unreachable(packet));
            }
            Verdict::RejectV6 => self.answer(reply::v6_unreachable(packet)),
            Verdict::DropIcmp => Counters::add(&self.counters.rejected_icmp, 1),
            Verdict::Drop => {}
        }
    }

    fn tcp(&mut self, key: FlowKey, opens: bool, packet: &[u8]) {
        if let Some(flow) = self.flows.get(&key) {
            match flow.try_send(packet.to_vec()) {
                Ok(()) | Err(mpsc::error::TrySendError::Full(_)) => return,
                // The connection has ended; this may open the next one.
                Err(mpsc::error::TrySendError::Closed(_)) => {
                    self.flows.remove(&key);
                }
            }
        }
        if !opens {
            return self.answer(reply::tcp_reset(packet));
        }
        if self.flows.len() >= MAX_CONNECTIONS {
            self.flows.retain(|_, flow| !flow.is_closed());
        }
        let mux = self.link.borrow().clone();
        let Some(mux) = mux.filter(|_| self.flows.len() < MAX_CONNECTIONS) else {
            return self.answer(reply::tcp_reset(packet));
        };
        let target = if key.target.port() == 53 {
            Target::DnsTcp
        } else {
            Target::Tcp(key.target)
        };
        let (sender, packets) = mpsc::channel(FLOW_QUEUE);
        self.flows.insert(key, sender);
        let seed = self.random.hash_one((key, Instant::now()));
        let connection = self.counters.activity.open(key, mux.transport());
        let context = flow::Context {
            mux,
            out: self.out.clone(),
            counters: Arc::clone(&self.counters),
            connection: Arc::clone(&connection),
        };
        let packet = packet.to_vec();
        tokio::spawn(async move {
            let counters = Arc::clone(&context.counters);
            counters.connections.fetch_add(1, Ordering::Relaxed);
            flow::run(key, target, packet, seed, packets, context).await;
            counters.connections.fetch_sub(1, Ordering::Relaxed);
            counters.activity.close(&connection);
        });
    }

    fn dns(&mut self, program: SocketAddrV4, resolver: SocketAddrV4, query: Vec<u8>) {
        Counters::add(&self.counters.dns, 1);
        let Some(mux) = self.link.borrow().clone() else {
            return;
        };
        let Ok(permit) = Arc::clone(&self.queries).try_acquire_owned() else {
            return;
        };
        let out = self.out.clone();
        let counters = Arc::clone(&self.counters);
        tokio::spawn(async move {
            let start = Instant::now();
            let answer = dns::resolve(&mux, &query).await;
            // Before the program gets the answer: it connects right after.
            if let Some((name, kind)) = dns::question(&query) {
                counters.activity.looked_up(Lookup {
                    name,
                    kind,
                    answer: answer
                        .as_ref()
                        .map_or(Answer::Missing, |answer| dns::read(answer)),
                    took: start.elapsed(),
                    end: Instant::now(),
                });
            }
            if let Ok(answer) = answer {
                let _ = out.send(reply::udp(resolver, program, &answer)).await;
            }
            drop(permit);
        });
    }

    /// Sends an answer of hx itself. It is dropped when the device is slow:
    /// the program repeats what it wanted.
    fn answer(&self, packet: Option<Vec<u8>>) {
        if let Some(packet) = packet {
            let _ = self.out.try_send(packet);
        }
    }
}

/// Serves the TUN device until it fails.
pub async fn run(
    tun: Tun,
    server: SocketAddrV4,
    link: watch::Receiver<Option<Mux>>,
    counters: Arc<Counters>,
) -> io::Result<()> {
    let (out, mut to_device) = mpsc::channel::<Vec<u8>>(OUT_QUEUE);
    let mut stack = Stack::new(server, link, out, counters);
    let tun = Arc::new(tun);
    let writer = {
        let tun = Arc::clone(&tun);
        tokio::spawn(async move {
            while let Some(packet) = to_device.recv().await {
                // A packet the kernel does not take concerns only itself.
                let _ = tun.write(&packet).await;
            }
        })
    };
    let mut packet = vec![0; usize::from(MTU)];
    let result = loop {
        match tun.read(&mut packet).await {
            Ok(0) => break Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(len) => stack.handle(&packet[..len]),
            Err(err) => break Err(err),
        }
    };
    writer.abort();
    result
}
