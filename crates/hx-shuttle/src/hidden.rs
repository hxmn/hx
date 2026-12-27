//! The hidden subcommands: hx runs them itself, on this machine and on the
//! server.

use std::net::{IpAddr, SocketAddrV4};

use tokio::runtime::Runtime;

use crate::{dial, fd, server};

/// `hx __shuttle-server [DNS]`
pub fn run_server(dns: Option<IpAddr>) -> Result<(), String> {
    let resolv_conf = std::fs::read_to_string("/etc/resolv.conf").unwrap_or_default();
    let resolvers = server::resolvers(dns, &resolv_conf);
    let runtime = Runtime::new().map_err(|err| err.to_string())?;
    let result = runtime.block_on(async { server::serve(fd::open_stdio()?, resolvers).await });
    result.map_err(|err| err.to_string())
}

/// `hx __shuttle-dial <IP> <PORT> <TUN>`
pub fn run_dial(server: SocketAddrV4, tun: &str) -> Result<(), String> {
    let runtime = Runtime::new().map_err(|err| err.to_string())?;
    runtime.block_on(dial::run(server, tun))
}
