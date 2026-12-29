//! Opens the TUN device.

use std::io;

use ipnet::Ipv4Net;
use tun_rs::{DeviceBuilder, SyncDevice};

use crate::lock::TunDevice;

/// The largest packet on the device.
pub const MTU: u16 = 9000;

const DEVICE_NAME: &str = "hxtun0";

/// The names `--dry-run` shows.
pub const SAMPLE_NAME: &str = if cfg!(target_os = "macos") {
    "utun9"
} else {
    DEVICE_NAME
};

/// Opens the device with the first address of `net`; the second one is the
/// resolver's. The device lasts as long as its descriptor.
///
/// # Errors
///
/// Fails when the system gives no device, or `network` has fewer than two
/// addresses.
pub fn open(network: Ipv4Net) -> io::Result<(SyncDevice, TunDevice)> {
    let mut hosts = network.hosts();
    let (Some(own), Some(resolver)) = (hosts.next(), hosts.next()) else {
        return Err(io::Error::other("the tunnel needs two addresses"));
    };
    let builder = DeviceBuilder::new().mtu(MTU);
    #[cfg(target_os = "macos")]
    let builder = builder
        .with(|options| {
            options.associate_route(false);
        })
        .ipv4(own, network.prefix_len(), Some(resolver));
    #[cfg(not(target_os = "macos"))]
    let builder = builder
        .name(DEVICE_NAME)
        .ipv4(own, network.prefix_len(), None);
    let device = builder.build_sync()?;
    let name = device.name()?;
    Ok((device, TunDevice { name, resolver }))
}
