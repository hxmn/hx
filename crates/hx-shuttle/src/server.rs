//! `hx __shuttle-server`: runs on the server as a plain user and opens the
//! real connections.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use tokio::time::timeout;

use crate::mux::{self, Stream};
use crate::proto::{ACCEPTED, Connect, Target};
use crate::relay::relay;

mod fast;

/// How long one resolver may take before the next one is asked.
const DNS_TIMEOUT: Duration = Duration::from_secs(3);

/// The client pings every second. Longer silence means that it is gone and
/// sshd has not noticed.
const CLIENT_SILENCE: Duration = Duration::from_secs(120);

/// The resolvers the server asks: `dns`, or those of `resolv.conf`.
pub fn resolvers(dns: Option<IpAddr>, resolv_conf: &str) -> Vec<SocketAddr> {
    let addresses: Vec<IpAddr> = match dns {
        Some(address) => vec![address],
        None => {
            let listed: Vec<IpAddr> = resolv_conf
                .lines()
                .filter_map(|line| {
                    let mut words = line.split_whitespace();
                    (words.next() == Some("nameserver")).then(|| words.next()?.parse().ok())?
                })
                .collect();
            // resolv.conf(5): without an entry it is the local machine.
            if listed.is_empty() {
                vec![Ipv4Addr::LOCALHOST.into()]
            } else {
                listed
            }
        }
    };
    addresses.into_iter().map(|ip| (ip, 53).into()).collect()
}

/// Serves one client until the connection ends.
pub async fn serve<T>(io: T, resolvers: Vec<SocketAddr>) -> io::Result<()>
where
    T: AsyncRead + AsyncWrite + Unpin,
{
    let resolvers: Arc<[SocketAddr]> = resolvers.into();
    let (gone, mut client_gone) = tokio::sync::mpsc::channel::<()>(1);
    let accept = |stream| {
        let resolvers = Arc::clone(&resolvers);
        let gone = gone.clone();
        tokio::spawn(async move {
            // An error concerns this stream only and ends it.
            let _ = handle(stream, &resolvers, &gone).await;
        });
    };
    tokio::select! {
        result = mux::serve(io, accept) => result,
        _ = client_gone.recv() => Ok(()),
    }
}

async fn handle(
    mut stream: Stream,
    resolvers: &Arc<[SocketAddr]>,
    gone: &tokio::sync::mpsc::Sender<()>,
) -> io::Result<()> {
    let target = Target::read(&mut stream).await?;
    stream.write_u8(ACCEPTED).await?;
    stream.flush().await?;
    match target {
        Target::Control => {
            if echo_pings(&mut stream).await {
                let _ = gone.send(()).await;
            }
            Ok(())
        }
        Target::FastPath => fast::offer(stream, resolvers).await,
        target => reach(stream, target, resolvers).await,
    }
}

/// Joins the stream to what it leads to, whichever way it came.
async fn reach(mut stream: Stream, target: Target, resolvers: &[SocketAddr]) -> io::Result<()> {
    match target {
        // Only the connection inside ssh is in charge.
        Target::Control | Target::FastPath => Err(io::ErrorKind::InvalidInput.into()),
        Target::Tcp(address) => connect(stream, &[address.into()]).await,
        Target::DnsTcp => connect(stream, resolvers).await,
        Target::DnsQuery => {
            let len = stream.read_u16().await?;
            let mut query = vec![0; len.into()];
            stream.read_exact(&mut query).await?;
            let answer = ask(&query, resolvers).await.unwrap_or_default();
            stream.write_u16(answer.len() as u16).await?;
            stream.write_all(&answer).await?;
            stream.shutdown().await
        }
    }
}

/// Echoes pings. Returns `true` when the client has gone silent.
async fn echo_pings(stream: &mut Stream) -> bool {
    loop {
        match timeout(CLIENT_SILENCE, stream.read_u32()).await {
            Ok(Ok(number)) => {
                if stream.write_u32(number).await.is_err() || stream.flush().await.is_err() {
                    return false;
                }
            }
            Ok(Err(_)) => return false,
            Err(_) => return true,
        }
    }
}

async fn connect(mut stream: Stream, addresses: &[SocketAddr]) -> io::Result<()> {
    let result = TcpStream::connect(addresses).await;
    let answer = match &result {
        Ok(_) => Connect::Connected,
        Err(err) if err.kind() == io::ErrorKind::ConnectionRefused => Connect::Refused,
        Err(_) => Connect::Unreachable,
    };
    stream.write_u8(answer.to_byte()).await?;
    stream.flush().await?;
    if let Ok(socket) = result {
        socket.set_nodelay(true)?;
        relay(socket, stream).await;
    }
    Ok(())
}

/// Asks each resolver in turn. A truncated answer is passed on as it is: the
/// program then repeats the query over TCP.
async fn ask(query: &[u8], resolvers: &[SocketAddr]) -> io::Result<Vec<u8>> {
    let mut last = io::Error::from(io::ErrorKind::NotFound);
    for resolver in resolvers {
        match timeout(DNS_TIMEOUT, ask_one(query, *resolver)).await {
            Ok(Ok(answer)) => return Ok(answer),
            Ok(Err(err)) => last = err,
            Err(_) => last = io::ErrorKind::TimedOut.into(),
        }
    }
    Err(last)
}

async fn ask_one(query: &[u8], resolver: SocketAddr) -> io::Result<Vec<u8>> {
    let any: IpAddr = match resolver {
        SocketAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
        SocketAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
    };
    let socket = UdpSocket::bind((any, 0)).await?;
    socket.connect(resolver).await?;
    socket.send(query).await?;
    let mut answer = vec![0; usize::from(u16::MAX)];
    loop {
        let len = socket.recv(&mut answer).await?;
        // The first two bytes are the query's id.
        if len >= 2 && query.len() >= 2 && answer[..2] == query[..2] {
            answer.truncate(len);
            return Ok(answer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolvers_come_from_the_flag_or_resolv_conf() {
        let conf = "# comment\nsearch example.com\nnameserver 192.0.2.1\nnameserver ::1\n\
                    nameserver fe80::1%eth0\nnameserver\n";
        let expected: Vec<SocketAddr> =
            vec!["192.0.2.1:53".parse().unwrap(), "[::1]:53".parse().unwrap()];
        assert_eq!(resolvers(None, conf), expected);
        assert_eq!(resolvers(None, ""), ["127.0.0.1:53".parse().unwrap()]);
        let flag = Some("9.9.9.9".parse().unwrap());
        assert_eq!(resolvers(flag, conf), ["9.9.9.9:53".parse().unwrap()]);
    }
}
