//! Async reads and writes on a descriptor that hx did not open itself: the
//! TUN device from the root helper, and the server helper's stdin and stdout.

use std::io;
use std::os::fd::{AsFd, OwnedFd};

use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use tokio::net::unix::pipe::{Receiver, Sender};

/// Must be called inside a tokio runtime.
///
/// # Errors
///
/// Fails when `fd` cannot be watched for data.
pub fn into_reader(fd: OwnedFd) -> io::Result<Receiver> {
    set_nonblocking(&fd)?;
    Receiver::from_owned_fd_unchecked(fd)
}

/// Must be called inside a tokio runtime.
///
/// # Errors
///
/// Fails when `fd` cannot be watched for room.
pub fn into_writer(fd: OwnedFd) -> io::Result<Sender> {
    set_nonblocking(&fd)?;
    Sender::from_owned_fd_unchecked(fd)
}

/// This process's stdin and stdout as one stream.
///
/// # Errors
///
/// Fails when one of them cannot be watched, such as a regular file.
pub fn open_stdio() -> io::Result<tokio::io::Join<Receiver, Sender>> {
    let input = into_reader(rustix::io::dup(rustix::stdio::stdin())?)?;
    let output = into_writer(rustix::io::dup(rustix::stdio::stdout())?)?;
    Ok(tokio::io::join(input, output))
}

fn set_nonblocking(fd: impl AsFd) -> io::Result<()> {
    let flags = fcntl_getfl(&fd)?;
    Ok(fcntl_setfl(&fd, flags | OFlags::NONBLOCK)?)
}
