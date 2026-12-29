//! The fast path: QUIC straight to the server helper, next to the ssh
//! connection that is in charge (ADR-0010).

use std::collections::VecDeque;
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::{Duration, Instant};

use bytes::Bytes;
use hx_shuttle_root::ipc::error_text;
use quinn::{Connection, VarInt};
use tokio::io::AsyncReadExt;
use tokio::sync::{mpsc, oneshot};
use tokio::task::{JoinError, JoinHandle};
use tokio::time::timeout;

use crate::dial::{self, DialError};
use crate::mux::Mux;
use crate::protocol::{Offer, Target};
use crate::quic::{self, Identity, QuicError};

/// Which UDP port of the server to use, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FastPathPort {
    /// None at all.
    Off,
    /// One that the server finds free.
    AnyPort,
    /// This one.
    Port(u16),
}

const PING_INTERVAL: Duration = Duration::from_secs(1);

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

const MAX_SILENCE: Duration = Duration::from_secs(5);

const PING_TIMEOUT: Duration = Duration::from_secs(2);

const RETRY_INTERVAL: Duration = Duration::from_secs(60);

/// Why there is no fast path.
#[derive(Debug, thiserror::Error)]
pub enum FastPathError {
    /// There is no QUIC connection.
    #[error(transparent)]
    Quic(#[from] QuicError),
    /// The server cannot be reached past the tunnel.
    #[error(transparent)]
    Dial(#[from] DialError),
    /// The stream for the arrangements broke.
    #[error(transparent)]
    Stream(#[from] io::Error),
    /// Opening the socket was cut short.
    #[error(transparent)]
    Task(#[from] JoinError),
    /// The server offers no port.
    #[error("the server has no free UDP port for it")]
    NoPort,
    /// The root helper refused, or is gone.
    #[error("the packet filter was not opened for it")]
    FilterClosed,
    /// Something on the way drops UDP.
    #[error("UDP port {0} does not answer")]
    NoAnswer(u16),
}

/// What happens on the fast path.
pub enum FastEvent {
    /// The packet filter must let UDP to this port of the server through.
    /// The answer says whether it does.
    Open(u16, oneshot::Sender<bool>),
    /// Streams can be opened. Whether to use them is another question.
    Up(Mux),
    /// The answer to a ping took this long.
    Latency(Duration),
    /// A ping got no answer.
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
    #[must_use]
    pub fn start(ssh: Mux, server: Ipv4Addr, tun: String, port: u16) -> Self {
        let (sender, events) = mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            if let Err(why) = keep_fast_path(&ssh, server, tun, port, &sender).await {
                let _ = sender.send(FastEvent::Unavailable(error_text(&why)));
            }
        });
        Self { events, task }
    }

    /// The next event. Never returns once there will be none.
    pub async fn next_event(&mut self) -> FastEvent {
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

struct ClosingConnection(Connection);

impl Drop for ClosingConnection {
    fn drop(&mut self) {
        self.0.close(VarInt::from_u32(0), b"");
    }
}

async fn keep_fast_path(
    ssh: &Mux,
    server: Ipv4Addr,
    tun: String,
    port: u16,
    events: &mpsc::UnboundedSender<FastEvent>,
) -> Result<(), FastPathError> {
    let identity = Identity::new()?;
    let fingerprint = identity.fingerprint();
    let arrange = async {
        let mut stream = ssh.open(Target::FastPath).await?;
        Offer { port, fingerprint }.write(&mut stream).await?;
        let offer = Offer::read(&mut stream).await?;
        Ok::<_, io::Error>((stream, offer))
    };
    let (mut stream, offer) = arrange.await?;
    if offer.port == 0 {
        return Err(FastPathError::NoPort);
    }
    let (open, opened) = oneshot::channel();
    let _ = events.send(FastEvent::Open(offer.port, open));
    if opened.await != Ok(true) {
        return Err(FastPathError::FilterClosed);
    }
    let to = SocketAddrV4::new(server, offer.port);
    let probing = async {
        loop {
            let event = match connect(to, &tun, &identity, offer.fingerprint).await {
                Ok(connection) => FastEvent::Down(measure_until_down(connection, events).await),
                Err(why) => FastEvent::Unavailable(error_text(&why)),
            };
            let _ = events.send(event);
            tokio::time::sleep(RETRY_INTERVAL).await;
        }
    };
    // The port is open for as long as this stream lasts: docs/adrs/ADR-0010-shuttle-server-helper-and-transport.md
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
) -> Result<ClosingConnection, FastPathError> {
    let tun = tun.to_string();
    let socket = tokio::task::spawn_blocking(move || dial::open_udp_socket(*to.ip(), &tun));
    let socket = socket.await??;
    let connecting = quic::connect(socket, to, identity, expected);
    match timeout(CONNECT_TIMEOUT, connecting).await {
        Ok(connection) => Ok(ClosingConnection(connection?)),
        Err(_) => Err(FastPathError::NoAnswer(to.port())),
    }
}

async fn measure_until_down(
    connection: ClosingConnection,
    events: &mpsc::UnboundedSender<FastEvent>,
) -> String {
    let connection = &connection.0;
    let _ = events.send(FastEvent::Up(Mux::Quic(connection.clone())));
    let mut ticks = tokio::time::interval(PING_INTERVAL);
    let mut sent: VecDeque<(u32, Instant)> = VecDeque::new();
    let mut number = 0_u32;
    // Only pings prove that both directions work: docs/adrs/ADR-0010-shuttle-server-helper-and-transport.md
    let mut alive = Instant::now();
    loop {
        tokio::select! {
            _ = ticks.tick() => {
                if alive.elapsed() >= MAX_SILENCE {
                    return format!("no answer for {} seconds", alive.elapsed().as_secs());
                }
                while sent.front().is_some_and(|(_, at)| at.elapsed() >= PING_TIMEOUT) {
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
