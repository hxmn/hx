//! A connection to the server helper: ssh, the streams in it, and pings.

use std::collections::VecDeque;
use std::io;
use std::net::SocketAddrV4;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use tokio::io::{
    AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader, ReadBuf, split,
};
use tokio::process::{Child, ChildStderr, Command};
use tokio::sync::{mpsc, oneshot};

use crate::fetch::Source;
use crate::mux::{self, Mux};
use crate::proto::Target;
use crate::ssh::Destination;
use crate::ssh::bootstrap::{self, Binary};
use crate::ssh::command::SshCommand;

const PING_EVERY: Duration = Duration::from_secs(1);

/// Everything that stays the same from one connection to the next.
pub struct Server {
    pub destination: Destination,
    pub address: SocketAddrV4,
    pub hx: PathBuf,
    pub source: Source,
    pub dns: Option<std::net::IpAddr>,
    pub dead_after: Duration,
    pub newer_options: Vec<&'static str>,
    /// Known after the first connection. A new one must not need a download.
    pub binary: Option<Binary>,
}

/// A running connection. Dropping it ends ssh.
pub struct Link {
    pub mux: Mux,
    ssh: Child,
    alive: Alive,
    last_words: oneshot::Receiver<String>,
}

/// The time of the last byte from the server.
#[derive(Clone)]
struct Alive {
    start: Instant,
    millis: Arc<AtomicU64>,
}

impl Alive {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            millis: Arc::default(),
        }
    }

    fn touch(&self) {
        let millis = self.start.elapsed().as_millis() as u64;
        self.millis.store(millis, Ordering::Relaxed);
    }

    fn silence(&self) -> Duration {
        let last = Duration::from_millis(self.millis.load(Ordering::Relaxed));
        self.start.elapsed().saturating_sub(last)
    }
}

/// Notes the time of every byte read.
struct Watched<R> {
    inner: R,
    alive: Alive,
}

impl<R: AsyncRead + Unpin> AsyncRead for Watched<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let result = Pin::new(&mut self.inner).poll_read(cx, buf);
        if buf.filled().len() > before {
            self.alive.touch();
        }
        result
    }
}

/// Connects to the server and starts the helper there. With `batch`, ssh
/// never asks, and what it prints becomes part of the error; without it, the
/// user sees it. Latencies go to `pings`.
pub async fn connect(
    server: &mut Server,
    tun: Option<&str>,
    batch: bool,
    pings: mpsc::UnboundedSender<Duration>,
) -> Result<Link, String> {
    let remote = bootstrap::remote_command(server.dns);
    let command = SshCommand {
        destination: &server.destination,
        server: server.address,
        hx: &server.hx,
        tun,
        dead_after: server.dead_after,
        batch,
        newer: &server.newer_options,
        remote: &remote,
    };
    let mut ssh = Command::new("ssh")
        .args(command.arguments()?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(if batch {
            Stdio::piped()
        } else {
            Stdio::inherit()
        })
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| format!("cannot run ssh: {err}"))?;
    let (Some(mut to), Some(from)) = (ssh.stdin.take(), ssh.stdout.take()) else {
        unreachable!("both are pipes");
    };
    let mut last_words = collect_last_words(ssh.stderr.take());
    let alive = Alive::new();
    let mut from = BufReader::new(Watched {
        inner: from,
        alive: alive.clone(),
    });
    let started = async {
        let system = bootstrap::read_system(&mut from).await?;
        if server.binary.is_none() {
            let source = server.source.clone();
            let found = tokio::task::spawn_blocking(move || source.find(&system)).await;
            server.binary = Some(found.map_err(|err| err.to_string())??);
        }
        let Some(binary) = &server.binary else {
            unreachable!("set above");
        };
        bootstrap::start(&mut from, &mut to, binary).await?;
        let mux = mux::client(tokio::io::join(from, to));
        let control = mux.open(Target::Control).await;
        let control = control.map_err(|err| format!("the server helper does not answer: {err}"))?;
        Ok((mux, control))
    };
    let (mux, control) = match started.await {
        Ok(started) => started,
        Err(message) => {
            drop(ssh);
            // ssh knows better why it ended.
            let words = (&mut last_words).await.unwrap_or_default();
            return Err(if words.is_empty() { message } else { words });
        }
    };
    tokio::spawn(ping(control, pings));
    alive.touch();
    Ok(Link {
        mux,
        ssh,
        alive,
        last_words,
    })
}

impl Link {
    /// How long nothing has come from the server.
    pub fn silence(&self) -> Duration {
        self.alive.silence()
    }

    /// Waits until ssh or the streams in it end, and says why.
    pub async fn ended(&mut self) -> String {
        tokio::select! {
            () = self.mux.closed() => {}
            _ = self.ssh.wait() => {}
        }
        let _ = self.ssh.start_kill();
        let words = tokio::time::timeout(Duration::from_secs(1), &mut self.last_words).await;
        match words {
            Ok(Ok(words)) if !words.is_empty() => words,
            _ => "ssh ended".into(),
        }
    }
}

/// The last line ssh prints, once it has ended. The user sees the others'
/// stderr directly.
fn collect_last_words(stderr: Option<ChildStderr>) -> oneshot::Receiver<String> {
    let (sender, receiver) = oneshot::channel();
    tokio::spawn(async move {
        let mut last = String::new();
        if let Some(stderr) = stderr {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let line = line.trim();
                // The closing remark hides the reason.
                if !line.is_empty() && !line.starts_with("Connection closed by UNKNOWN") {
                    last = line.to_string();
                }
            }
        }
        let _ = sender.send(last);
    });
    receiver
}

/// Sends a number every second and measures how long it takes to come back.
async fn ping(control: mux::Stream, pings: mpsc::UnboundedSender<Duration>) {
    let (mut from, mut to) = split(control);
    let sent = Mutex::new(VecDeque::new());
    let sending = async {
        let mut ticks = tokio::time::interval(PING_EVERY);
        for number in 0_u32.. {
            ticks.tick().await;
            if let Ok(mut sent) = sent.lock() {
                sent.push_back((number, Instant::now()));
            }
            to.write_u32(number).await?;
            to.flush().await?;
        }
        Ok(())
    };
    let receiving = async {
        loop {
            let number = from.read_u32().await?;
            let Ok(mut sent) = sent.lock() else {
                return Ok(());
            };
            while let Some((expected, at)) = sent.pop_front() {
                if expected == number {
                    let _ = pings.send(at.elapsed());
                    break;
                }
            }
        }
    };
    // An error means that the link has ended, which others notice too.
    let _: io::Result<((), ())> = async { tokio::try_join!(sending, receiving) }.await;
}
