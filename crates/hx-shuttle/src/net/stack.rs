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
use crate::activity::{DnsAnswer, Lookup};
use crate::mux::{MAX_CONNECTIONS, Mux};
use crate::protocol::Target;
use crate::statistics::Counters;

const FLOW_QUEUE: usize = 256;

const TUN_QUEUE: usize = 1024;

const MAX_QUERIES: usize = 512;

/// Sorts the packets of programs: to a connection, to DNS, or back with a
/// refusal.
pub struct Stack {
    server: SocketAddrV4,
    link: watch::Receiver<Option<Mux>>,
    to_tun: mpsc::Sender<Vec<u8>>,
    counters: Arc<Counters>,
    flows: HashMap<FlowKey, mpsc::Sender<Vec<u8>>>,
    queries: Arc<tokio::sync::Semaphore>,
    random: RandomState,
}

impl Stack {
    /// Packets for programs are sent to `out`.
    pub fn new(
        server: SocketAddrV4,
        link: watch::Receiver<Option<Mux>>,
        to_tun: mpsc::Sender<Vec<u8>>,
        counters: Arc<Counters>,
    ) -> Self {
        Self {
            server,
            link,
            to_tun,
            counters,
            flows: HashMap::new(),
            queries: Arc::new(tokio::sync::Semaphore::new(MAX_QUERIES)),
            random: RandomState::new(),
        }
    }

    /// Handles one packet a program sent.
    pub fn on_packet(&mut self, packet: &[u8]) {
        match classify(packet, self.server) {
            Verdict::Tcp { key, opens } => self.on_segment(key, opens, packet),
            Verdict::ResetTcp => self.send_reply(reply::tcp_reset(packet)),
            Verdict::Dns {
                program,
                resolver,
                query,
            } => self.on_query(program, resolver, query.to_vec()),
            Verdict::RejectUdp => {
                Counters::add(&self.counters.rejected_udp, 1);
                self.send_reply(reply::port_unreachable(packet));
            }
            Verdict::RejectV6 => self.send_reply(reply::v6_unreachable(packet)),
            Verdict::DropIcmp => Counters::add(&self.counters.rejected_icmp, 1),
            Verdict::Drop => {}
        }
    }

    fn on_segment(&mut self, key: FlowKey, opens: bool, packet: &[u8]) {
        if let Some(flow) = self.flows.get(&key) {
            match flow.try_send(packet.to_vec()) {
                Ok(()) | Err(mpsc::error::TrySendError::Full(_)) => return,
                Err(mpsc::error::TrySendError::Closed(_)) => {
                    self.flows.remove(&key);
                }
            }
        }
        if !opens {
            return self.send_reply(reply::tcp_reset(packet));
        }
        if self.flows.len() >= MAX_CONNECTIONS {
            self.flows.retain(|_, flow| !flow.is_closed());
        }
        let mux = self.link.borrow().clone();
        let Some(mux) = mux.filter(|_| self.flows.len() < MAX_CONNECTIONS) else {
            return self.send_reply(reply::tcp_reset(packet));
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
        let context = flow::FlowContext {
            mux,
            to_tun: self.to_tun.clone(),
            counters: Arc::clone(&self.counters),
            connection: Arc::clone(&connection),
        };
        let packet = packet.to_vec();
        tokio::spawn(async move {
            let counters = Arc::clone(&context.counters);
            counters.connections.fetch_add(1, Ordering::Relaxed);
            flow::run_flow(key, target, packet, seed, packets, context).await;
            counters.connections.fetch_sub(1, Ordering::Relaxed);
            counters.activity.close(&connection);
        });
    }

    fn on_query(&mut self, program: SocketAddrV4, resolver: SocketAddrV4, query: Vec<u8>) {
        Counters::add(&self.counters.dns, 1);
        let Some(mux) = self.link.borrow().clone() else {
            return;
        };
        let Ok(permit) = Arc::clone(&self.queries).try_acquire_owned() else {
            return;
        };
        let to_tun = self.to_tun.clone();
        let counters = Arc::clone(&self.counters);
        tokio::spawn(async move {
            let start = Instant::now();
            let answer = dns::resolve(&mux, &query).await;
            if let Some((name, kind)) = dns::parse_question(&query) {
                counters.activity.add_lookup(Lookup {
                    name,
                    record_type: kind,
                    answer: answer
                        .as_ref()
                        .map_or(DnsAnswer::Missing, |answer| dns::parse_answer(answer)),
                    took: start.elapsed(),
                    end: Instant::now(),
                });
            }
            if let Ok(answer) = answer {
                let _ = to_tun
                    .send(reply::udp_packet(resolver, program, &answer))
                    .await;
            }
            drop(permit);
        });
    }

    fn send_reply(&self, packet: Option<Vec<u8>>) {
        if let Some(packet) = packet {
            let _ = self.to_tun.try_send(packet);
        }
    }
}

/// Serves the TUN device until it fails.
///
/// # Errors
///
/// Fails when the device does. That is the only way it ends.
pub async fn run_stack(
    tun: Tun,
    server: SocketAddrV4,
    link: watch::Receiver<Option<Mux>>,
    counters: Arc<Counters>,
) -> io::Result<()> {
    let (out, mut to_device) = mpsc::channel::<Vec<u8>>(TUN_QUEUE);
    let mut stack = Stack::new(server, link, out, counters);
    let tun = Arc::new(tun);
    let writer = {
        let tun = Arc::clone(&tun);
        tokio::spawn(async move {
            while let Some(packet) = to_device.recv().await {
                let _ = tun.write(&packet).await;
            }
        })
    };
    let mut packet = vec![0; usize::from(MTU)];
    let result = loop {
        match tun.read(&mut packet).await {
            Ok(0) => break Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(len) => stack.on_packet(packet.get(..len).unwrap_or_default()),
            Err(err) => break Err(err),
        }
    };
    writer.abort();
    result
}
