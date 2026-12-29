//! Many streams over one connection: yamux inside ssh, or QUIC.

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use crate::protocol::{self, Target};
use crate::quic::QuicStream;
use crate::transport::Transport;

mod yamux;

pub use yamux::{client, serve};

/// Connections open at once; more are refused.
pub const MAX_CONNECTIONS: usize = 4096;

/// Room for the control stream and for DNS queries next to the connections.
pub const MAX_STREAMS: usize = MAX_CONNECTIONS + 1024;

/// Opens streams to the other side.
#[derive(Clone)]
pub enum Mux {
    /// Inside the ssh connection.
    Ssh(yamux::Opener),
    /// Over the fast path.
    Quic(quinn::Connection),
}

impl Mux {
    /// Opens a stream to `target` and waits until the server has seen it.
    ///
    /// # Errors
    ///
    /// Fails when the connection is gone, or the server refuses the target.
    pub async fn open(&self, target: Target) -> io::Result<Stream> {
        let mut stream = match self {
            Mux::Ssh(opener) => Stream::Ssh(opener.open().await?),
            Mux::Quic(connection) => Stream::Quic(
                connection
                    .open_bi()
                    .await
                    .map_err(|_| closed_error())?
                    .into(),
            ),
        };
        target.write(&mut stream).await?;
        protocol::read_accepted(&mut stream).await?;
        Ok(stream)
    }

    /// The way its streams take.
    #[must_use]
    pub fn transport(&self) -> Transport {
        match self {
            Mux::Ssh(_) => Transport::Ssh,
            Mux::Quic(_) => Transport::Quic,
        }
    }

    /// Waits until the connection under the streams is gone.
    pub async fn wait_for_close(&self) {
        match self {
            Mux::Ssh(opener) => opener.wait_for_close().await,
            Mux::Quic(connection) => {
                connection.closed().await;
            }
        }
    }
}

fn closed_error() -> io::Error {
    io::Error::new(io::ErrorKind::ConnectionAborted, "the tunnel is closed")
}

/// One stream. A stream that is dropped, or whose connection breaks, ends
/// like one that is finished; the frames of [`crate::protocol`] tell the
/// difference.
pub enum Stream {
    /// Inside the ssh connection.
    Ssh(yamux::YamuxStream),
    /// Over the fast path.
    Quic(QuicStream),
}

impl AsyncRead for Stream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Stream::Ssh(stream) => Pin::new(stream).poll_read(cx, buf),
            Stream::Quic(stream) => Pin::new(stream).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Stream::Ssh(stream) => Pin::new(stream).poll_write(cx, buf),
            Stream::Quic(stream) => Pin::new(stream).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Stream::Ssh(stream) => Pin::new(stream).poll_flush(cx),
            Stream::Quic(stream) => Pin::new(stream).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Stream::Ssh(stream) => Pin::new(stream).poll_shutdown(cx),
            Stream::Quic(stream) => Pin::new(stream).poll_shutdown(cx),
        }
    }
}
