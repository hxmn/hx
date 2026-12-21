//! `hx __shuttle-dial`: connects ssh to the server, past the tunnel.
//!
//! The routes lead everything into the TUN device. A socket that is bound to
//! the physical interface ignores them, and needs neither root nor a route
//! of its own.

use std::io;
use std::net::SocketAddrV4;
use std::time::Duration;

use hx_shuttle_root::network::{interface_for, look};
use hx_shuttle_root::system::RealSystem;
use tokio::io::{AsyncWriteExt, copy};
use tokio::net::{TcpSocket, TcpStream};
use tokio::time::timeout;

use crate::fd;

const TIMEOUT: Duration = Duration::from_secs(15);

/// Copies between stdin, stdout and `server`. `tun` is the interface to
/// avoid.
pub async fn run(server: SocketAddrV4, tun: &str) -> Result<(), String> {
    let (_, routes) = look(&mut RealSystem)?;
    let interface = interface_for(&routes, *server.ip(), Some(tun))
        .ok_or_else(|| format!("no network leads to {}", server.ip()))?;
    let mut socket = timeout(TIMEOUT, connect(server, interface))
        .await
        .map_err(|_| format!("{server} does not answer"))?
        .map_err(|err| format!("cannot connect to {server} through {interface}: {err}"))?;
    let (mut input, mut output) = fd::stdio().map_err(|err| err.to_string())?.into_inner();
    let (mut from_server, mut to_server) = socket.split();
    let up = async {
        copy(&mut input, &mut to_server).await?;
        to_server.shutdown().await
    };
    let down = async { copy(&mut from_server, &mut output).await };
    // When the server has closed, nothing is left to be said.
    let result = tokio::select! {
        result = down => result.map(|_| ()),
        Err(err) = up => Err(err),
    };
    result.map_err(|err| err.to_string())
}

pub async fn connect(server: SocketAddrV4, interface: &str) -> io::Result<TcpStream> {
    let socket = TcpSocket::new_v4()?;
    bind_to(&socket, interface)?;
    let stream = socket.connect(server.into()).await?;
    stream.set_nodelay(true)?;
    Ok(stream)
}

#[cfg(target_os = "linux")]
fn bind_to(socket: &TcpSocket, interface: &str) -> io::Result<()> {
    socket2::SockRef::from(socket).bind_device(Some(interface.as_bytes()))
}

#[cfg(target_os = "macos")]
fn bind_to(socket: &TcpSocket, interface: &str) -> io::Result<()> {
    use std::net::{SocketAddr, ToSocketAddrs};
    // The scope of a link-local address is the interface's number.
    let scoped = (format!("fe80::1%{interface}"), 0)
        .to_socket_addrs()?
        .next();
    let index = match scoped {
        Some(SocketAddr::V6(address)) => std::num::NonZeroU32::new(address.scope_id()),
        _ => None,
    };
    let index = index.ok_or_else(|| io::Error::other("no such interface"))?;
    socket2::SockRef::from(socket).bind_device_by_index_v4(Some(index))
}

#[cfg(test)]
mod tests {
    use super::*;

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
