//! What travels inside the streams between hx and its server helper.
//!
//! Every stream starts with a [`Target`] sent by the client. The server
//! answers at once with [`ACCEPTED`], which also tells yamux that the stream
//! is acknowledged: it allows only 256 unacknowledged streams, and a
//! connection to a host that never answers would hold its place for minutes.
//! A TCP target is then answered with a [`Connect`] byte, and both sides send
//! data in frames, so that the end of the data can be told from a tunnel or
//! a connection that broke: yamux reports both as the end of the stream.

use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// The first byte the server sends on every stream.
pub const ACCEPTED: u8 = 0xa5;

/// The largest payload of one frame.
pub const MAX_FRAME: usize = 16 * 1024;

/// Bytes in front of a frame's payload.
pub const FRAME_HEADER: usize = 2;

/// Where a stream leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Pings. The first stream of a session.
    Control,
    /// A TCP connection to this address.
    Tcp(SocketAddrV4),
    /// One DNS query and its answer, each behind a 16-bit length.
    DnsQuery,
    /// A TCP connection to the server's resolver.
    DnsTcp,
    /// Asks for the fast path, which exists as long as this stream. Starts
    /// with an [`Offer`], answered with an [`Offer`].
    FastPath,
}

/// One side of the fast path: its UDP port and the fingerprint of its
/// certificate. The client asks for a port, or leaves the choice with 0. The
/// server answers with port 0 when it cannot offer one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offer {
    pub port: u16,
    pub fingerprint: [u8; 32],
}

impl Offer {
    pub async fn write(self, stream: &mut (impl AsyncWrite + Unpin)) -> io::Result<()> {
        stream.write_u16(self.port).await?;
        stream.write_all(&self.fingerprint).await?;
        stream.flush().await
    }

    pub async fn read(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<Offer> {
        let port = stream.read_u16().await?;
        let mut fingerprint = [0; 32];
        stream.read_exact(&mut fingerprint).await?;
        Ok(Offer { port, fingerprint })
    }
}

impl Target {
    const LEN: usize = 7;

    fn encode(self) -> [u8; Target::LEN] {
        let (kind, address) = match self {
            Target::Control => (0, None),
            Target::Tcp(address) => (1, Some(address)),
            Target::DnsQuery => (2, None),
            Target::DnsTcp => (3, None),
            Target::FastPath => (4, None),
        };
        let mut bytes = [0; Target::LEN];
        bytes[0] = kind;
        if let Some(address) = address {
            bytes[1..5].copy_from_slice(&address.ip().octets());
            bytes[5..7].copy_from_slice(&address.port().to_be_bytes());
        }
        bytes
    }

    fn decode(bytes: [u8; Target::LEN]) -> io::Result<Target> {
        let [kind, a, b, c, d, high, low] = bytes;
        match kind {
            0 => Ok(Target::Control),
            1 => Ok(Target::Tcp(SocketAddrV4::new(
                Ipv4Addr::new(a, b, c, d),
                u16::from_be_bytes([high, low]),
            ))),
            2 => Ok(Target::DnsQuery),
            3 => Ok(Target::DnsTcp),
            4 => Ok(Target::FastPath),
            _ => Err(invalid("unknown kind of stream")),
        }
    }

    pub async fn write(self, stream: &mut (impl AsyncWrite + Unpin)) -> io::Result<()> {
        stream.write_all(&self.encode()).await?;
        stream.flush().await
    }

    pub async fn read(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<Target> {
        let mut bytes = [0; Target::LEN];
        stream.read_exact(&mut bytes).await?;
        Target::decode(bytes)
    }
}

/// How the server's attempt to connect ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connect {
    Connected,
    Refused,
    /// No route, no answer, or not permitted.
    Unreachable,
}

impl Connect {
    pub fn to_byte(self) -> u8 {
        match self {
            Connect::Connected => 0,
            Connect::Refused => 1,
            Connect::Unreachable => 2,
        }
    }

    pub fn from_byte(byte: u8) -> io::Result<Connect> {
        match byte {
            0 => Ok(Connect::Connected),
            1 => Ok(Connect::Refused),
            2 => Ok(Connect::Unreachable),
            _ => Err(invalid("unknown answer to a connection request")),
        }
    }
}

/// Reads the server's [`ACCEPTED`].
pub async fn read_accepted(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<()> {
    match stream.read_u8().await? {
        ACCEPTED => Ok(()),
        _ => Err(invalid("unexpected answer from the server helper")),
    }
}

/// Reads one frame into `buffer`. `None` is the regular end of the data; a
/// stream that ends without it is an error of kind `UnexpectedEof`.
pub async fn read_frame(
    stream: &mut (impl AsyncRead + Unpin),
    buffer: &mut Vec<u8>,
) -> io::Result<Option<()>> {
    let len = usize::from(stream.read_u16().await?);
    if len == 0 {
        return Ok(None);
    }
    if len > MAX_FRAME {
        return Err(invalid("frame too long"));
    }
    buffer.resize(len, 0);
    stream.read_exact(buffer).await?;
    Ok(Some(()))
}

/// Fills in the header of a frame whose payload starts at [`FRAME_HEADER`].
///
/// # Panics
///
/// When the payload is empty or longer than [`MAX_FRAME`].
pub fn seal_frame(frame: &mut [u8]) {
    let len = frame.len() - FRAME_HEADER;
    assert!((1..=MAX_FRAME).contains(&len), "frame of {len} bytes");
    frame[..FRAME_HEADER].copy_from_slice(&(len as u16).to_be_bytes());
}

/// Marks the regular end of the data.
pub async fn write_end(stream: &mut (impl AsyncWrite + Unpin)) -> io::Result<()> {
    stream.write_all(&[0; FRAME_HEADER]).await?;
    stream.flush().await
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_round_trip() {
        for target in [
            Target::Control,
            Target::Tcp(SocketAddrV4::new(Ipv4Addr::new(203, 0, 113, 9), 8443)),
            Target::DnsQuery,
            Target::DnsTcp,
            Target::FastPath,
        ] {
            assert_eq!(Target::decode(target.encode()).unwrap(), target);
        }
        assert!(Target::decode([9; 7]).is_err());
    }

    #[test]
    fn connect_answers_round_trip() {
        for answer in [Connect::Connected, Connect::Refused, Connect::Unreachable] {
            assert_eq!(Connect::from_byte(answer.to_byte()).unwrap(), answer);
        }
        assert!(Connect::from_byte(7).is_err());
    }

    #[tokio::test]
    async fn frames_tell_the_end_from_a_broken_stream() {
        let mut wire = Vec::new();
        let mut frame = vec![0; FRAME_HEADER];
        frame.extend_from_slice(b"hello");
        seal_frame(&mut frame);
        wire.extend_from_slice(&frame);
        write_end(&mut wire).await.unwrap();

        let mut buffer = Vec::new();
        let mut whole = wire.as_slice();
        assert_eq!(read_frame(&mut whole, &mut buffer).await.unwrap(), Some(()));
        assert_eq!(buffer, b"hello");
        assert_eq!(read_frame(&mut whole, &mut buffer).await.unwrap(), None);

        for cut in [0, 1, 4] {
            let mut broken = &wire[..cut];
            let err = read_frame(&mut broken, &mut buffer).await.unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof, "cut at {cut}");
        }
        let mut long = &[0xff, 0xff, 0][..];
        assert!(read_frame(&mut long, &mut buffer).await.is_err());
    }
}
