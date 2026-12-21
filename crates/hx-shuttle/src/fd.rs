//! Async reads and writes on a descriptor that hx did not open itself: the
//! TUN device from the root helper, and the server helper's stdin and stdout.
//!
//! tokio's `AsyncFd` needs `unsafe` to be used soundly. Its pipe types do
//! the same job for any descriptor that can be polled, and take ownership of
//! it safely.

use std::io;
use std::os::fd::{AsFd, OwnedFd};

use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use tokio::net::unix::pipe::{Receiver, Sender};

/// Must be called inside a tokio runtime.
pub fn reader(fd: OwnedFd) -> io::Result<Receiver> {
    set_nonblocking(&fd)?;
    Receiver::from_owned_fd_unchecked(fd)
}

/// Must be called inside a tokio runtime.
pub fn writer(fd: OwnedFd) -> io::Result<Sender> {
    set_nonblocking(&fd)?;
    Sender::from_owned_fd_unchecked(fd)
}

/// This process's stdin and stdout as one stream. Reading them through
/// tokio's own stdin would copy everything through a blocking thread.
pub fn stdio() -> io::Result<tokio::io::Join<Receiver, Sender>> {
    let input = reader(rustix::io::dup(rustix::stdio::stdin())?)?;
    let output = writer(rustix::io::dup(rustix::stdio::stdout())?)?;
    Ok(tokio::io::join(input, output))
}

fn set_nonblocking(fd: impl AsFd) -> io::Result<()> {
    let flags = fcntl_getfl(&fd)?;
    Ok(fcntl_setfl(&fd, flags | OFlags::NONBLOCK)?)
}
