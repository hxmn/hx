//! Probes for the fast path and keeps it: QUIC straight to the server
//! helper, next to the ssh connection that is in charge.

use std::collections::VecDeque;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::{Duration, Instant};

use bytes::Bytes;
use quinn::{Connection, VarInt};
use tokio::io::AsyncReadExt;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::dial;
use crate::mux::Mux;
use crate::proto::{Offer, Target};
use crate::quic::{self, Identity};

/// Which UDP port of the server to use, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fast {
    Off,
    /// One that the server finds free.
    AnyPort,
    Port(u16),
}

const PING_EVERY: Duration = Duration::from_secs(1);

/// How long the server may take to answer the first packet.
const CONNECT: Duration = Duration::from_secs(5);

/// No ping was answered for this long: QUIC is dead. ssh is there
/// to replace it, so this is short.
const SILENCE: Duration = Duration::from_secs(5);

/// A ping without an answer for this long is lost.
const LOST: Duration = Duration::from_secs(2);

const RETRY_EVERY: Duration = Duration::from_secs(60);

pub enum FastEvent {
    /// The packet filter must let UDP to this port of the server through.
    /// The answer says whether it does.
    Open(u16, oneshot::Sender<bool>),
    /// Streams can be opened. Whether to use them is another question.
    Up(Mux),
    Latency(Duration),
    PingLost,
    /// It worked, and is dead now.
    Down(String),
    /// It could not be set up.
    Unavailable(String),
}

/// The fast path of one ssh connection. Dropping it closes everything.
pub struct FastPath {
    events: mpsc::UnboundedReceiver<FastEvent>,
    task: JoinHandle<()>,
}

impl FastPath {
    /// `ssh` carries the arrangements, and `tun` is the interface to avoid.
    pub fn start(ssh: Mux, server: Ipv4Addr, tun: String, port: u16) -> Self {
        let (sender, events) = mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            if let Err(why) = keep(&ssh, server, tun, port, &sender).await {
                let _ = sender.send(FastEvent::Unavailable(why));
            }
        });
        Self { events, task }
    }

    /// The next event. Never returns once there will be none.
    pub async fn event(&mut self) -> FastEvent {
        match self.events.recv().await {
            Some(event) => event,
            None => std::future::pending().await,
        }
    }
}

impl Drop for FastPath {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Closes the connection and with it every stream, whoever else holds it.
struct Closing(Connection);

impl Drop for Closing {
    fn drop(&mut self) {
        self.0.close(VarInt::from_u32(0), b"");
    }
}

/// Arranges the fast path over ssh, then connects again and again. Returns
/// an error if the server cannot offer it.
async fn keep(
    ssh: &Mux,
    server: Ipv4Addr,
    tun: String,
    port: u16,
    events: &mpsc::UnboundedSender<FastEvent>,
) -> Result<(), String> {
    let identity = Identity::new()?;
    let fingerprint = identity.fingerprint();
    let arrange = async {
        let mut stream = ssh.open(Target::FastPath).await?;
        Offer { port, fingerprint }.write(&mut stream).await?;
        let offer = Offer::read(&mut stream).await?;
        Ok::<_, std::io::Error>((stream, offer))
    };
    let (mut stream, offer) = arrange.await.map_err(|err| err.to_string())?;
    if offer.port == 0 {
        return Err("the server has no free UDP port for it".into());
    }
    let (open, opened) = oneshot::channel();
    let _ = events.send(FastEvent::Open(offer.port, open));
    if opened.await != Ok(true) {
        return Err("the packet filter was not opened for it".into());
    }
    let to = SocketAddrV4::new(server, offer.port);
    let probing = async {
        loop {
            let event = match connect(to, &tun, &identity, offer.fingerprint).await {
                Ok(connection) => FastEvent::Down(run(connection, events).await),
                Err(why) => FastEvent::Unavailable(why),
            };
            let _ = events.send(event);
            tokio::time::sleep(RETRY_EVERY).await;
        }
    };
    // The server keeps the port open for as long as this stream lasts.
    tokio::select! {
        () = probing => {}
        _ = stream.read_u8() => {}
    }
    Ok(())
}

async fn connect(
    to: SocketAddrV4,
    tun: &str,
    identity: &Identity,
    expected: quic::Fingerprint,
) -> Result<Closing, String> {
    let tun = tun.to_string();
    // The network may have changed, so the interface is looked up each time.
    let socket = tokio::task::spawn_blocking(move || dial::udp_socket(*to.ip(), &tun));
    let socket = socket.await.map_err(|err| err.to_string())??;
    let connecting = quic::connect(socket, to, identity, expected);
    match timeout(CONNECT, connecting).await {
        Ok(result) => result.map(Closing),
        Err(_) => Err(format!("UDP port {} does not answer", to.port())),
    }
}

/// Measures the connection until it dies. Returns why.
async fn run(connection: Closing, events: &mpsc::UnboundedSender<FastEvent>) -> String {
    let connection = &connection.0;
    let _ = events.send(FastEvent::Up(Mux::Quic(connection.clone())));
    let mut ticks = tokio::time::interval(PING_EVERY);
    let mut sent: VecDeque<(u32, Instant)> = VecDeque::new();
    let mut number = 0_u32;
    // Other packets are no proof: when only the way there is blocked, the
    // server still repeats what it has sent. Pings do not wait behind data.
    let mut alive = Instant::now();
    loop {
        tokio::select! {
            _ = ticks.tick() => {
                if alive.elapsed() >= SILENCE {
                    return format!("no answer for {} seconds", alive.elapsed().as_secs());
                }
                while sent.front().is_some_and(|(_, at)| at.elapsed() >= LOST) {
                    sent.pop_front();
                    let _ = events.send(FastEvent::PingLost);
                }
                number = number.wrapping_add(1);
                sent.push_back((number, Instant::now()));
                let ping = Bytes::copy_from_slice(&number.to_be_bytes());
                if let Err(err) = connection.send_datagram(ping) {
                    return err.to_string();
                }
            }
            answer = connection.read_datagram() => match answer {
                Ok(answer) => {
                    let place = sent.iter().position(|(number, _)| number.to_be_bytes() == *answer);
                    alive = Instant::now();
                    if let Some((_, at)) = place.and_then(|place| sent.remove(place)) {
                        let _ = events.send(FastEvent::Latency(at.elapsed()));
                    }
                }
                Err(err) => return err.to_string(),
            }
        }
    }
}
