//! The hidden subcommands: hx runs them itself, on this machine and on the
//! server.

use std::io;
use std::net::{IpAddr, SocketAddrV4};

use tokio::runtime::Runtime;

use crate::dial::{self, DialError};
use crate::{fd, server};

/// `hx __shuttle-server [DNS]`
///
/// # Errors
///
/// Fails when stdin or stdout cannot be used, and when the connection breaks.
pub fn run_server(dns: Option<IpAddr>) -> io::Result<()> {
    let resolv_conf = std::fs::read_to_string("/etc/resolv.conf").unwrap_or_default();
    let resolvers = server::resolvers(dns, &resolv_conf);
    Runtime::new()?.block_on(async { server::serve(fd::open_stdio()?, resolvers).await })
}

/// `hx __shuttle-dial <IP> <PORT> <TUN>`
///
/// # Errors
///
/// Fails when [`dial::run`] does.
pub fn run_dial(server: SocketAddrV4, tun: &str) -> Result<(), DialError> {
    Runtime::new()?.block_on(dial::run(server, tun))
}
