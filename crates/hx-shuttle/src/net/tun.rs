//! Reads and writes packets on the TUN device the root helper opened.

use std::io::{self, IoSlice, IoSliceMut};
use std::os::fd::OwnedFd;

use tokio::net::unix::pipe::{Receiver, Sender};

use crate::fd;

/// macOS puts the address family in front of every packet.
const HEADER: usize = if cfg!(target_os = "macos") { 4 } else { 0 };

pub struct Tun {
    from_programs: Receiver,
    to_programs: Sender,
}

impl Tun {
    /// Must be called inside a tokio runtime.
    pub fn new(fd: OwnedFd) -> io::Result<Self> {
        Ok(Self {
            to_programs: fd::writer(fd.try_clone()?)?,
            from_programs: fd::reader(fd)?,
        })
    }

    /// Reads one packet and returns its length.
    pub async fn read(&self, packet: &mut [u8]) -> io::Result<usize> {
        let mut header = [0; HEADER];
        loop {
            self.from_programs.readable().await?;
            let mut buffers = [IoSliceMut::new(&mut header), IoSliceMut::new(packet)];
            match self
                .from_programs
                .try_read_vectored(&mut buffers[skipped()..])
            {
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {}
                result => return Ok(result?.saturating_sub(HEADER)),
            }
        }
    }

    pub async fn write(&self, packet: &[u8]) -> io::Result<()> {
        let header = family(packet);
        let buffers = [IoSlice::new(&header), IoSlice::new(packet)];
        loop {
            self.to_programs.writable().await?;
            match self.to_programs.try_write_vectored(&buffers[skipped()..]) {
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {}
                result => return result.map(|_| ()),
            }
        }
    }
}

/// How many of the two buffers to leave out: Linux has no header.
fn skipped() -> usize {
    usize::from(HEADER == 0)
}

/// `AF_INET` or `AF_INET6` of macOS, in network byte order.
fn family(packet: &[u8]) -> [u8; 4] {
    let version = packet.first().map_or(4, |byte| byte >> 4);
    [0, 0, 0, if version == 6 { 30 } else { 2 }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_header_names_the_family() {
        assert_eq!(family(&[0x45]), [0, 0, 0, 2]);
        assert_eq!(family(&[0x60]), [0, 0, 0, 30]);
    }
}
