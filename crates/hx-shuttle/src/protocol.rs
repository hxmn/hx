//! What travels inside the streams between hx and its server helper
//! (`docs/specs/SPEC-0006-shuttle-protocol.md`).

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
    /// The UDP port, or 0 for any or none.
    pub port: u16,
    /// The hash of the sender's certificate.
    pub fingerprint: [u8; 32],
}

impl Offer {
    /// Sends it.
    ///
    /// # Errors
    ///
    /// Fails when the stream does.
    pub async fn write(self, stream: &mut (impl AsyncWrite + Unpin)) -> io::Result<()> {
        stream.write_u16(self.port).await?;
        stream.write_all(&self.fingerprint).await?;
        stream.flush().await
    }

    /// Receives one.
    ///
    /// # Errors
    ///
    /// Fails when the stream does or ends early.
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
            _ => Err(invalid_data("unknown kind of stream")),
        }
    }

    /// Sends it.
    ///
    /// # Errors
    ///
    /// Fails when the stream does.
    pub async fn write(self, stream: &mut (impl AsyncWrite + Unpin)) -> io::Result<()> {
        stream.write_all(&self.encode()).await?;
        stream.flush().await
    }

    /// Receives one.
    ///
    /// # Errors
    ///
    /// Fails when the stream does or ends early, and when it names no known
    /// target.
    pub async fn read(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<Target> {
        let mut bytes = [0; Target::LEN];
        stream.read_exact(&mut bytes).await?;
        Target::decode(bytes)
    }
}

/// How the server's attempt to connect ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectResult {
    /// The target took the connection.
    Connected,
    /// The target refused the connection.
    Refused,
    /// No route, no answer, or not permitted.
    Unreachable,
}

impl ConnectResult {
    /// The byte that stands for it.
    #[must_use]
    pub fn to_byte(self) -> u8 {
        match self {
            ConnectResult::Connected => 0,
            ConnectResult::Refused => 1,
            ConnectResult::Unreachable => 2,
        }
    }

    /// What a byte stands for.
    ///
    /// # Errors
    ///
    /// Fails when the byte stands for nothing.
    pub fn from_byte(byte: u8) -> io::Result<ConnectResult> {
        match byte {
            0 => Ok(ConnectResult::Connected),
            1 => Ok(ConnectResult::Refused),
            2 => Ok(ConnectResult::Unreachable),
            _ => Err(invalid_data("unknown answer to a connection request")),
        }
    }
}

/// Reads the server's [`ACCEPTED`].
///
/// # Errors
///
/// Fails when the stream does, and when anything else comes.
pub async fn read_accepted(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<()> {
    match stream.read_u8().await? {
        ACCEPTED => Ok(()),
        _ => Err(invalid_data("unexpected answer from the server helper")),
    }
}

/// Reads one frame into `buffer`. `None` is the regular end of the data; a
/// stream that ends without it is an error of kind `UnexpectedEof`.
///
/// # Errors
///
/// Fails when the stream does or ends without the mark, and when the frame is
/// longer than [`MAX_FRAME`].
pub async fn read_frame(
    stream: &mut (impl AsyncRead + Unpin),
    buffer: &mut Vec<u8>,
) -> io::Result<Option<()>> {
    let len = usize::from(stream.read_u16().await?);
    if len == 0 {
        return Ok(None);
    }
    if len > MAX_FRAME {
        return Err(invalid_data("frame too long"));
    }
    buffer.resize(len, 0);
    stream.read_exact(buffer).await?;
    Ok(Some(()))
}

/// Fills in the header of a frame whose payload starts at [`FRAME_HEADER`].
///
/// # Errors
///
/// When the payload is empty or longer than [`MAX_FRAME`].
pub fn seal_frame(frame: &mut [u8]) -> io::Result<()> {
    let Some((header, payload)) = frame.split_first_chunk_mut::<FRAME_HEADER>() else {
        return Err(invalid_data("frame without a header"));
    };
    match u16::try_from(payload.len()) {
        Ok(len) if (1..=MAX_FRAME).contains(&payload.len()) => *header = len.to_be_bytes(),
        _ => return Err(invalid_data("frame of a wrong length")),
    }
    Ok(())
}

/// Marks the regular end of the data.
///
/// # Errors
///
/// Fails when the stream does.
pub async fn write_end(stream: &mut (impl AsyncWrite + Unpin)) -> io::Result<()> {
    stream.write_all(&[0; FRAME_HEADER]).await?;
    stream.flush().await
}

fn invalid_data(message: &str) -> io::Error {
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
        for answer in [
            ConnectResult::Connected,
            ConnectResult::Refused,
            ConnectResult::Unreachable,
        ] {
            assert_eq!(ConnectResult::from_byte(answer.to_byte()).unwrap(), answer);
        }
        assert!(ConnectResult::from_byte(7).is_err());
    }

    #[tokio::test]
    async fn frames_tell_the_end_from_a_broken_stream() {
        let mut wire = Vec::new();
        let mut frame = vec![0; FRAME_HEADER];
        frame.extend_from_slice(b"hello");
        seal_frame(&mut frame).unwrap();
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
        assert!(seal_frame(&mut [0; FRAME_HEADER]).is_err());
        assert!(seal_frame(&mut vec![0; FRAME_HEADER + MAX_FRAME + 1]).is_err());
        let mut long = &[0xff, 0xff, 0][..];
        assert!(read_frame(&mut long, &mut buffer).await.is_err());
    }
}
