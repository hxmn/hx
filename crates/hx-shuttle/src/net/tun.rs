//! Reads and writes packets on the TUN device the root helper opened.

use std::io::{self, IoSlice, IoSliceMut};
use std::os::fd::OwnedFd;

use tokio::net::unix::pipe::{Receiver, Sender};

use crate::fd;

// macOS puts the address family in front of every packet: docs/specs/SPEC-0004-macos.md
const HEADER_SIZE: usize = if cfg!(target_os = "macos") { 4 } else { 0 };

/// The TUN device, as packets.
pub struct Tun {
    from_programs: Receiver,
    to_programs: Sender,
}

impl Tun {
    /// Must be called inside a tokio runtime.
    ///
    /// # Errors
    ///
    /// Fails when `fd` cannot be watched for packets.
    pub fn new(fd: OwnedFd) -> io::Result<Self> {
        Ok(Self {
            to_programs: fd::into_writer(fd.try_clone()?)?,
            from_programs: fd::into_reader(fd)?,
        })
    }

    /// Reads one packet and returns its length.
    ///
    /// # Errors
    ///
    /// Fails when the device is gone.
    pub async fn read(&self, packet: &mut [u8]) -> io::Result<usize> {
        let mut header = [0; HEADER_SIZE];
        loop {
            self.from_programs.readable().await?;
            let mut buffers = [IoSliceMut::new(&mut header), IoSliceMut::new(packet)];
            match self
                .from_programs
                .try_read_vectored(&mut buffers[skipped_buffers()..])
            {
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {}
                result => return Ok(result?.saturating_sub(HEADER_SIZE)),
            }
        }
    }

    /// Hands one packet to the programs of this machine.
    ///
    /// # Errors
    ///
    /// Fails when the device is gone or refuses the packet.
    pub async fn write(&self, packet: &[u8]) -> io::Result<()> {
        let header = family_header(packet);
        let buffers = [IoSlice::new(&header), IoSlice::new(packet)];
        loop {
            self.to_programs.writable().await?;
            match self
                .to_programs
                .try_write_vectored(&buffers[skipped_buffers()..])
            {
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {}
                result => return result.map(|_| ()),
            }
        }
    }
}

fn skipped_buffers() -> usize {
    usize::from(HEADER_SIZE == 0)
}

fn family_header(packet: &[u8]) -> [u8; 4] {
    let version = packet.first().map_or(4, |byte| byte >> 4);
    [0, 0, 0, if version == 6 { 30 } else { 2 }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_header_names_the_family() {
        assert_eq!(family_header(&[0x45]), [0, 0, 0, 2]);
        assert_eq!(family_header(&[0x60]), [0, 0, 0, 30]);
    }
}
