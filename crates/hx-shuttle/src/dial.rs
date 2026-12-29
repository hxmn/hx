//! `hx __shuttle-dial`: connects ssh to the server, past the tunnel
//! (ADR-0009).

use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::time::Duration;

use hx_shuttle_root::network::{interface_for, read_network};
use hx_shuttle_root::system::{RealSystem, ToolError};
use socket2::SockRef;
use tokio::io::{AsyncWriteExt, copy};
use tokio::net::{TcpSocket, TcpStream};
use tokio::time::timeout;

use crate::fd;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// Why the server cannot be reached past the tunnel.
#[derive(Debug, thiserror::Error)]
pub enum DialError {
    /// The routes of the machine cannot be read.
    #[error(transparent)]
    Tool(#[from] ToolError),
    /// The machine is offline.
    #[error("no network leads to {0}")]
    NoRoute(Ipv4Addr),
    /// The network interface cannot be used.
    #[error("cannot use {interface}")]
    Interface {
        /// The name of the interface.
        interface: String,
        /// What the system reported.
        source: io::Error,
    },
    /// The server refused, or the network did.
    #[error("cannot connect to {server} through {interface}")]
    Connect {
        /// The address of the server.
        server: SocketAddrV4,
        /// The name of the interface.
        interface: String,
        /// What the system reported.
        source: io::Error,
    },
    /// Nothing came back in time.
    #[error("{0} does not answer")]
    NoAnswer(SocketAddrV4),
    /// The connection or a pipe to ssh broke.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Copies between stdin, stdout and `server`. `tun` is the interface to
/// avoid.
///
/// # Errors
///
/// Fails when no network leads to the server, when it does not answer, and when
/// the connection breaks.
pub async fn run(server: SocketAddrV4, tun: &str) -> Result<(), DialError> {
    let interface = &find_interface(*server.ip(), tun)?;
    let mut socket = timeout(CONNECT_TIMEOUT, connect(server, interface))
        .await
        .map_err(|_| DialError::NoAnswer(server))?
        .map_err(|source| DialError::Connect {
            server,
            interface: interface.clone(),
            source,
        })?;
    let (mut input, mut output) = fd::open_stdio()?.into_inner();
    let (mut from_server, mut to_server) = socket.split();
    let up = async {
        copy(&mut input, &mut to_server).await?;
        to_server.shutdown().await
    };
    let down = async { copy(&mut from_server, &mut output).await };
    let result = tokio::select! {
        result = down => result.map(|_| ()),
        Err(err) = up => Err(err),
    };
    Ok(result?)
}

fn find_interface(server: Ipv4Addr, tun: &str) -> Result<String, DialError> {
    let (_, routes) = read_network(&mut RealSystem)?;
    interface_for(&routes, server, Some(tun))
        .map(ToString::to_string)
        .ok_or(DialError::NoRoute(server))
}

/// A UDP socket that reaches `server` past the tunnel.
///
/// # Errors
///
/// Fails when no network leads to the server, or its interface cannot be used.
pub fn open_udp_socket(server: Ipv4Addr, tun: &str) -> Result<UdpSocket, DialError> {
    let interface = find_interface(server, tun)?;
    let bound = || {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        bind_to(&SockRef::from(&socket), &interface)?;
        Ok(socket)
    };
    bound().map_err(|source| DialError::Interface { interface, source })
}

/// Connects to `server` through `interface`, whatever the routes say.
///
/// # Errors
///
/// Fails when the interface does not exist or the server does not answer.
pub async fn connect(server: SocketAddrV4, interface: &str) -> io::Result<TcpStream> {
    let socket = TcpSocket::new_v4()?;
    bind_to(&SockRef::from(&socket), interface)?;
    let stream = socket.connect(server.into()).await?;
    stream.set_nodelay(true)?;
    Ok(stream)
}

#[cfg(target_os = "linux")]
fn bind_to(socket: &SockRef<'_>, interface: &str) -> io::Result<()> {
    socket.bind_device(Some(interface.as_bytes()))
}

#[cfg(target_os = "macos")]
fn bind_to(socket: &SockRef<'_>, interface: &str) -> io::Result<()> {
    use std::net::{SocketAddr, ToSocketAddrs};
    // The scope of a link-local address is the interface's number: docs/specs/SPEC-0004-macos.md
    let scoped = (format!("fe80::1%{interface}"), 0)
        .to_socket_addrs()?
        .next();
    let index = match scoped {
        Some(SocketAddr::V6(address)) => std::num::NonZeroU32::new(address.scope_id()),
        _ => None,
    };
    let index = index.ok_or_else(|| io::Error::other("no such interface"))?;
    socket.bind_device_by_index_v4(Some(index))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn udp_goes_through_the_named_interface_only() {
        let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
        let loopback = if cfg!(target_os = "macos") {
            "lo0"
        } else {
            "lo"
        };
        let sender = UdpSocket::bind("0.0.0.0:0").unwrap();
        bind_to(&SockRef::from(&sender), loopback).unwrap();
        sender
            .send_to(b"x", receiver.local_addr().unwrap())
            .unwrap();
        assert_eq!(receiver.recv(&mut [0; 8]).unwrap(), 1);
        assert!(bind_to(&SockRef::from(&sender), "hx-none0").is_err());
    }

    #[tokio::test]
    async fn connects_through_the_named_interface_only() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let std::net::SocketAddr::V4(address) = listener.local_addr().unwrap() else {
            unreachable!();
        };
        let loopback = if cfg!(target_os = "macos") {
            "lo0"
        } else {
            "lo"
        };
        connect(address, loopback).await.unwrap();
        assert!(connect(address, "hx-none0").await.is_err());
    }
}
