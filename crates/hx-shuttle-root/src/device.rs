//! Opens the TUN device.

use std::io;

use ipnet::Ipv4Net;
use tun_rs::{DeviceBuilder, SyncDevice};

use crate::lock::Tunnel;

/// The largest packet on the device. Its packets never travel further than
/// this machine, so it can be large, which makes hx faster.
pub const MTU: u16 = 9000;

/// The name on Linux. macOS chooses one itself.
const NAME: &str = "hxtun0";

/// The names `--dry-run` shows.
pub const SAMPLE_NAME: &str = if cfg!(target_os = "macos") {
    "utun9"
} else {
    NAME
};

/// Opens the device with the first address of `net`; the second one is the
/// resolver's. The device is gone when every copy of its descriptor is
/// closed.
pub fn open(net: Ipv4Net) -> io::Result<(SyncDevice, Tunnel)> {
    let mut hosts = net.hosts();
    let (Some(own), Some(resolver)) = (hosts.next(), hosts.next()) else {
        return Err(io::Error::other("the tunnel needs two addresses"));
    };
    let builder = DeviceBuilder::new().mtu(MTU);
    #[cfg(target_os = "macos")]
    let builder = builder
        .with(|options| {
            options.associate_route(false);
        })
        .ipv4(own, net.prefix_len(), Some(resolver));
    #[cfg(not(target_os = "macos"))]
    let builder = builder.name(NAME).ipv4(own, net.prefix_len(), None);
    let device = builder.build_sync()?;
    let name = device.name()?;
    Ok((device, Tunnel { name, resolver }))
}
