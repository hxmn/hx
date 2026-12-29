use std::future::poll_fn;
use std::io;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, oneshot};
use tokio_util::compat::{Compat, FuturesAsyncReadCompatExt, TokioAsyncReadCompatExt};
use yamux::{Config, Connection, Mode};

use super::{MAX_STREAMS, Mux, Stream, closed_error};

// yamux wants 256 KiB for each stream: docs/specs/SPEC-0006-shuttle-protocol.md
const MAX_RECEIVE_WINDOW: usize = 256 * 1024 * MAX_STREAMS;

pub type YamuxStream = Compat<yamux::Stream>;

type OpenRequest = oneshot::Sender<io::Result<YamuxStream>>;

/// Asks the task that drives the connection for streams.
#[derive(Clone)]
pub struct Opener {
    requests: mpsc::UnboundedSender<OpenRequest>,
}

impl Opener {
    pub async fn open(&self) -> io::Result<YamuxStream> {
        let (reply, answer) = oneshot::channel();
        self.requests.send(reply).map_err(|_| closed_error())?;
        answer.await.map_err(|_| closed_error())?
    }

    pub async fn wait_for_close(&self) {
        self.requests.closed().await;
    }
}

fn config() -> Config {
    let mut config = Config::default();
    // yamux checks the window against the streams, so it goes first: docs/specs/SPEC-0006-shuttle-protocol.md
    config.set_max_connection_receive_window(Some(MAX_RECEIVE_WINDOW));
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
    Mux::Ssh(Opener { requests })
}

/// The side that accepts streams: hands each one to `accept` until the
/// connection ends.
///
/// # Errors
///
/// Fails when `io` does, or when the other side breaks the protocol.
pub async fn serve<T>(io: T, mut accept: impl FnMut(Stream)) -> io::Result<()>
where
    T: AsyncRead + AsyncWrite + Unpin,
{
    let mut connection = Connection::new(io.compat(), config(), Mode::Server);
    while let Some(stream) = poll_fn(|cx| connection.poll_next_inbound(cx)).await {
        accept(Stream::Ssh(stream.map_err(io::Error::other)?.compat()));
    }
    Ok(())
}

struct Driver<T> {
    connection: Connection<Compat<T>>,
    queue: mpsc::UnboundedReceiver<OpenRequest>,
    waiting: Option<OpenRequest>,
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
                        let result = result
                            .map(FuturesAsyncReadCompatExt::compat)
                            .map_err(io::Error::other);
                        let _ = request.send(result);
                        continue;
                    }
                    Poll::Pending => self.waiting = Some(request),
                }
            }
            match self.connection.poll_next_inbound(cx) {
                Poll::Ready(Some(Ok(_))) => {}
                Poll::Ready(Some(Err(_)) | None) => return Poll::Ready(()),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}
