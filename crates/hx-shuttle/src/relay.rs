//! Copies one TCP connection between a socket and a stream, on the server.

use std::io;

use tokio::io::{AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::mux::Stream;
use crate::proto::{FRAME_HEADER, MAX_FRAME, read_frame, seal_frame, write_end};

/// Copies both ways until both directions have ended. When either breaks,
/// the other one is reset too, so that neither program mistakes a broken
/// connection for the end of the data.
pub async fn relay(mut socket: TcpStream, stream: Stream) {
    let (mut from_client, mut to_client) = tokio::io::split(stream);
    let (mut from_target, mut to_target) = socket.split();
    let up = async {
        let mut buffer = Vec::with_capacity(MAX_FRAME);
        while read_frame(&mut from_client, &mut buffer).await?.is_some() {
            to_target.write_all(&buffer).await?;
        }
        to_target.shutdown().await
    };
    let down = async {
        let mut frame = vec![0; FRAME_HEADER + MAX_FRAME];
        loop {
            let len = from_target.read(&mut frame[FRAME_HEADER..]).await?;
            if len == 0 {
                return write_end(&mut to_client).await;
            }
            write_frame(&mut to_client, &mut frame[..FRAME_HEADER + len]).await?;
        }
    };
    if tokio::try_join!(up, down).is_err() {
        // Close with a reset. Dropping the stream resets the other side.
        let _ = socket.set_zero_linger();
    }
}

/// Sends the payload that starts at [`FRAME_HEADER`].
pub async fn write_frame(
    stream: &mut (impl AsyncWrite + Unpin),
    frame: &mut [u8],
) -> io::Result<()> {
    seal_frame(frame);
    stream.write_all(frame).await?;
    stream.flush().await
}
