//! Many streams over one connection, with yamux.

use std::future::poll_fn;
use std::io;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, oneshot};
use tokio_util::compat::{Compat, FuturesAsyncReadCompatExt, TokioAsyncReadCompatExt};
use yamux::{Config, Connection, Mode};

use crate::proto::{self, Target};

/// Connections open at once; more are refused.
pub const MAX_CONNECTIONS: usize = 4096;

/// Room for the control stream and for DNS queries next to the connections.
const MAX_STREAMS: usize = MAX_CONNECTIONS + 1024;

/// yamux insists on 256 KiB for each stream.
const RECEIVE_WINDOW: usize = 256 * 1024 * MAX_STREAMS;

pub type Stream = Compat<yamux::Stream>;

type OpenRequest = oneshot::Sender<io::Result<Stream>>;

/// Opens streams to the other side.
#[derive(Clone)]
pub struct Mux {
    requests: mpsc::UnboundedSender<OpenRequest>,
}

impl Mux {
    /// Opens a stream to `target` and waits until the server has seen it.
    pub async fn open(&self, target: Target) -> io::Result<Stream> {
        let (reply, answer) = oneshot::channel();
        self.requests.send(reply).map_err(|_| closed())?;
        let mut stream = answer.await.map_err(|_| closed())??;
        target.write(&mut stream).await?;
        proto::read_accepted(&mut stream).await?;
        Ok(stream)
    }

    /// Waits until the connection under the streams is gone.
    pub async fn closed(&self) {
        self.requests.closed().await;
    }
}

fn closed() -> io::Error {
    io::Error::new(io::ErrorKind::ConnectionAborted, "the tunnel is closed")
}

fn config() -> Config {
    let mut config = Config::default();
    // The window is checked against the number of streams, so it goes first.
    config.set_max_connection_receive_window(Some(RECEIVE_WINDOW));
    config.set_max_num_streams(MAX_STREAMS);
    config
}

/// The side that opens streams.
pub fn client<T>(io: T) -> Mux
where
    T: AsyncRead + AsyncWrite + Send + Unpin + 'static,
{
    let (requests, queue) = mpsc::unbounded_channel();
    let connection = Connection::new(io.compat(), config(), Mode::Client);
    tokio::spawn(async move {
        let mut driver = Driver {
            connection,
            queue,
            waiting: None,
            finished: false,
        };
        poll_fn(|cx| driver.poll(cx)).await;
    });
    Mux { requests }
}

/// The side that accepts streams: hands each one to `accept` until the
/// connection ends.
pub async fn serve<T>(io: T, mut accept: impl FnMut(Stream)) -> io::Result<()>
where
    T: AsyncRead + AsyncWrite + Unpin,
{
    let mut connection = Connection::new(io.compat(), config(), Mode::Server);
    while let Some(stream) = poll_fn(|cx| connection.poll_next_inbound(cx)).await {
        accept(stream.map_err(io::Error::other)?.compat());
    }
    Ok(())
}

struct Driver<T> {
    connection: Connection<Compat<T>>,
    queue: mpsc::UnboundedReceiver<OpenRequest>,
    waiting: Option<OpenRequest>,
    /// Every [`Mux`] is gone: close the connection.
    finished: bool,
}

impl<T: AsyncRead + AsyncWrite + Unpin> Driver<T> {
    fn poll(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        loop {
            if self.finished {
                return self.connection.poll_close(cx).map(|_| ());
            }
            if self.waiting.is_none() {
                match self.queue.poll_recv(cx) {
                    Poll::Ready(Some(request)) => self.waiting = Some(request),
                    Poll::Ready(None) => {
                        self.finished = true;
                        continue;
                    }
                    Poll::Pending => {}
                }
            }
            if let Some(request) = self.waiting.take() {
                match self.connection.poll_new_outbound(cx) {
                    Poll::Ready(result) => {
                        let result = result.map(|s| s.compat()).map_err(io::Error::other);
                        // The caller may have given up waiting.
                        let _ = request.send(result);
                        continue;
                    }
                    Poll::Pending => self.waiting = Some(request),
                }
            }
            match self.connection.poll_next_inbound(cx) {
                // The server never opens streams; drop it.
                Poll::Ready(Some(Ok(_))) => {}
                Poll::Ready(Some(Err(_)) | None) => return Poll::Ready(()),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}
