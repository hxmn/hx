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
use tokio::task::JoinError;

use crate::fetch::{BinarySource, FetchError};
use crate::mux::{self, Mux};
use crate::protocol::Target;
use crate::ssh::Destination;
use crate::ssh::bootstrap::{self, Binary, BootstrapError};
use crate::ssh::command::{SshCommand, UnusablePathError};

const PING_INTERVAL: Duration = Duration::from_secs(1);

/// Why there is no connection to the server helper.
#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    /// ssh cannot be told to run hx.
    #[error(transparent)]
    Path(#[from] UnusablePathError),
    /// There is no ssh.
    #[error("cannot run ssh")]
    NoSsh(#[source] io::Error),
    /// ssh gave up, and this is the last thing it said.
    #[error("{0}")]
    Ssh(String),
    /// The server helper does not run.
    #[error(transparent)]
    Bootstrap(#[from] BootstrapError),
    /// There is no hx for the server.
    #[error(transparent)]
    Fetch(#[from] FetchError),
    /// Fetching hx was cut short.
    #[error(transparent)]
    Task(#[from] JoinError),
    /// The server helper runs, but no stream reaches it.
    #[error("the server helper does not answer")]
    NoAnswer(#[source] io::Error),
}

/// Everything that stays the same from one connection to the next.
pub struct LinkSettings {
    /// The server as the user typed it.
    pub destination: Destination,
    /// Its pinned address.
    pub address: SocketAddrV4,
    /// This program.
    pub hx: PathBuf,
    /// Where the binary for the server comes from.
    pub source: BinarySource,
    /// The resolver that the server asks.
    pub dns: Option<std::net::IpAddr>,
    /// How long the server may be silent.
    pub dead_after: Duration,
    /// Options that the ssh of this machine knows.
    pub newer_options: Vec<&'static str>,
    /// Known after the first connection. A new one must not need a download.
    pub binary: Option<Binary>,
}

/// A running connection. Dropping it ends ssh.
pub struct Link {
    /// Opens streams to the server helper.
    pub mux: Mux,
    ssh: Child,
    last_seen: LastSeen,
    last_words: oneshot::Receiver<String>,
}

#[derive(Clone)]
struct LastSeen {
    start: Instant,
    millis: Arc<AtomicU64>,
}

impl LastSeen {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            millis: Arc::default(),
        }
    }

    fn touch(&self) {
        let millis = u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.millis.store(millis, Ordering::Relaxed);
    }

    fn silence(&self) -> Duration {
        let last = Duration::from_millis(self.millis.load(Ordering::Relaxed));
        self.start.elapsed().saturating_sub(last)
    }
}

struct WatchedReader<R> {
    inner: R,
    last_seen: LastSeen,
}

impl<R: AsyncRead + Unpin> AsyncRead for WatchedReader<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let result = Pin::new(&mut self.inner).poll_read(cx, buf);
        if buf.filled().len() > before {
            self.last_seen.touch();
        }
        result
    }
}

/// Connects to the server and starts the helper there. With `batch`, ssh
/// never asks, and what it prints becomes part of the error; without it, the
/// user sees it. Latencies go to `pings`.
///
/// # Errors
///
/// Fails when ssh does, when there is no hx for the server, and when the helper
/// there does not answer.
pub async fn connect(
    server: &mut LinkSettings,
    tun: Option<&str>,
    batch: bool,
    pings: mpsc::UnboundedSender<Duration>,
) -> Result<Link, LinkError> {
    let remote = bootstrap::remote_command(server.dns);
    let command = SshCommand {
        destination: &server.destination,
        server: server.address,
        hx: &server.hx,
        tun,
        dead_after: server.dead_after,
        batch,
        newer_options: &server.newer_options,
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
        .map_err(LinkError::NoSsh)?;
    let (Some(mut to), Some(from)) = (ssh.stdin.take(), ssh.stdout.take()) else {
        return Err(LinkError::NoSsh(io::Error::other("ssh has no pipes")));
    };
    let mut last_words = collect_last_words(ssh.stderr.take());
    let alive = LastSeen::new();
    let mut from = BufReader::new(WatchedReader {
        inner: from,
        last_seen: alive.clone(),
    });
    let started = async {
        let system = bootstrap::read_system(&mut from).await?;
        let binary = match &mut server.binary {
            Some(binary) => binary,
            unknown => {
                let source = server.source.clone();
                let found = tokio::task::spawn_blocking(move || source.find_binary(&system));
                unknown.insert(found.await??)
            }
        };
        bootstrap::start_server(&mut from, &mut to, binary).await?;
        let mux = mux::client(tokio::io::join(from, to));
        let control = mux.open(Target::Control).await;
        Ok((mux, control.map_err(LinkError::NoAnswer)?))
    };
    let (mux, control) = match started.await {
        Ok(started) => started,
        Err(err) => {
            drop(ssh);
            let words = (&mut last_words).await.unwrap_or_default();
            return Err(if words.is_empty() {
                err
            } else {
                LinkError::Ssh(words)
            });
        }
    };
    tokio::spawn(send_pings(control, pings));
    alive.touch();
    Ok(Link {
        mux,
        ssh,
        last_seen: alive,
        last_words,
    })
}

impl Link {
    /// How long nothing has come from the server.
    pub fn silence(&self) -> Duration {
        self.last_seen.silence()
    }

    /// Waits until ssh or the streams in it end, and says why.
    pub async fn wait_for_end(&mut self) -> String {
        tokio::select! {
            () = self.mux.wait_for_close() => {}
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

fn collect_last_words(stderr: Option<ChildStderr>) -> oneshot::Receiver<String> {
    let (sender, receiver) = oneshot::channel();
    tokio::spawn(async move {
        let mut last = String::new();
        if let Some(stderr) = stderr {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let line = line.trim();
                // The closing remark hides the reason: docs/specs/SPEC-0002-ssh.md
                if !line.is_empty() && !line.starts_with("Connection closed by UNKNOWN") {
                    last = line.to_string();
                }
            }
        }
        let _ = sender.send(last);
    });
    receiver
}

async fn send_pings(control: mux::Stream, pings: mpsc::UnboundedSender<Duration>) {
    let (mut from, mut to) = split(control);
    let sent = Mutex::new(VecDeque::new());
    let sending = async {
        let mut ticks = tokio::time::interval(PING_INTERVAL);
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
    let _: io::Result<((), ())> = async { tokio::try_join!(sending, receiving) }.await;
}
