//! Messages between hx and its root helper (`docs/specs/SPEC-0007-shuttle-root.md`).

use std::error::Error;
use std::io::{self, IoSlice, IoSliceMut, Write};
use std::mem::MaybeUninit;
use std::net::Ipv4Addr;
use std::os::fd::{BorrowedFd, OwnedFd};
use std::os::unix::net::UnixStream;

use ipnet::Ipv4Net;
use rustix::io::{FdFlags, fcntl_setfd};
use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
    SendAncillaryMessage, SendFlags, recvmsg, sendmsg,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::policy::Policy;

const MAX_LINE: usize = 64 * 1024;

/// From hx to the helper. A socket that closes without `Stop` means that hx
/// has died.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum Request {
    /// Take the lock. The first message, sent once.
    Start {
        /// The server as the user typed it.
        host: String,
        /// What may leave the machine.
        policy: Policy,
    },
    /// Let UDP to this port of the server through, and to no other one; or
    /// none at all.
    FastPath(Option<u16>),
    /// Undo everything and exit.
    Stop,
}

/// From the helper to hx.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Notice {
    /// Everything is in place. The TUN device comes with this message.
    Locked {
        /// The name of the TUN device.
        tun: String,
        /// The address of the resolver behind it.
        resolver: Ipv4Addr,
        /// The local networks that stay reachable.
        local: Vec<Ipv4Net>,
        /// What does not work, though the lock is on.
        notes: Vec<String>,
    },
    /// Nothing is locked: the start failed and was undone.
    Failed(String),
    /// The answer to [`Request::FastPath`], or why it did not work.
    FastPath(Result<Option<u16>, String>),
    /// The local networks have changed.
    Local(Vec<Ipv4Net>),
    /// The filter was gone and is back.
    Relocked(String),
    /// The filter is gone and could not be loaded again.
    Unlocked(String),
    /// Everything is undone, except for these problems.
    Stopped(Vec<String>),
}

/// The text of an error in a message to people: its own, and that of
/// everything that caused it.
pub fn error_text(error: &(dyn Error + 'static)) -> String {
    std::iter::successors(Some(error), |&error| error.source())
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(": ")
}

/// Sends a message, together with a descriptor if there is one.
///
/// # Errors
///
/// Fails when the other side is gone.
pub fn send(
    mut stream: &UnixStream,
    message: &impl Serialize,
    fd: Option<BorrowedFd<'_>>,
) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    let mut rest = &line[..];
    if let Some(fd) = fd {
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        let fds = [fd];
        if !control.push(SendAncillaryMessage::ScmRights(&fds)) {
            return Err(io::Error::other("no room for the descriptor"));
        }
        let sent = sendmsg(
            stream,
            &[IoSlice::new(rest)],
            &mut control,
            SendFlags::empty(),
        )?;
        rest = rest.get(sent..).unwrap_or_default();
    }
    stream.write_all(rest)
}

/// Reads messages and the descriptors that come with them.
pub struct Reader {
    stream: UnixStream,
    buffer: Vec<u8>,
    fd: Option<OwnedFd>,
}

impl Reader {
    /// Reads from this end of the socket.
    #[must_use]
    pub fn new(stream: UnixStream) -> Self {
        Self {
            stream,
            buffer: Vec::new(),
            fd: None,
        }
    }

    /// Waits for the next message. `None` when the other side has closed.
    ///
    /// # Errors
    ///
    /// Fails when the socket does, and when a line is too long or is not a `T`.
    pub fn receive<T: DeserializeOwned>(&mut self) -> io::Result<Option<T>> {
        loop {
            if let Some(end) = self.buffer.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = self.buffer.drain(..=end).collect();
                return Ok(Some(serde_json::from_slice(&line)?));
            }
            if self.buffer.len() > MAX_LINE {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "line too long"));
            }
            if self.fill()? == 0 {
                return Ok(None);
            }
        }
    }

    /// The descriptor that came with a message.
    pub fn take_fd(&mut self) -> Option<OwnedFd> {
        self.fd.take()
    }

    fn fill(&mut self) -> io::Result<usize> {
        let mut bytes = [0; 4096];
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let received = loop {
            let mut into = [IoSliceMut::new(&mut bytes)];
            match recvmsg(&self.stream, &mut into, &mut control, RecvFlags::empty()) {
                Err(rustix::io::Errno::INTR) => {}
                Err(rustix::io::Errno::CONNRESET) => return Ok(0),
                result => break result?,
            }
        };
        for message in control.drain() {
            if let RecvAncillaryMessage::ScmRights(fds) = message {
                for fd in fds {
                    // Only hx may hold the device: docs/adrs/ADR-0009-shuttle-tunnel-and-lock.md
                    fcntl_setfd(&fd, FdFlags::CLOEXEC)?;
                    self.fd = Some(fd);
                }
            }
        }
        self.buffer.extend(bytes.iter().take(received.bytes));
        Ok(received.bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::samples::policy;
    use std::fs::File;
    use std::io::Read;
    use std::os::fd::AsFd;

    #[test]
    fn messages_arrive_with_a_descriptor() {
        let (hx, helper) = UnixStream::pair().unwrap();
        let start = Request::Start {
            host: "me@vps".into(),
            policy: policy(true, &["10.0.0.0/8"]),
        };
        send(&hx, &start, None).unwrap();
        send(&hx, &Request::Stop, None).unwrap();
        let mut reader = Reader::new(helper.try_clone().unwrap());
        assert_eq!(reader.receive::<Request>().unwrap(), Some(start));
        assert_eq!(reader.receive::<Request>().unwrap(), Some(Request::Stop));
        drop(reader);

        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(b"device").unwrap();
        let device = File::open(file.path()).unwrap();
        let notice = Notice::Locked {
            tun: "hxtun0".into(),
            resolver: "198.18.0.2".parse().unwrap(),
            local: vec![],
            notes: vec!["n".repeat(5_000)],
        };
        send(&helper, &notice, Some(device.as_fd())).unwrap();
        drop(device);
        let mut reader = Reader::new(hx);
        assert_eq!(reader.receive::<Notice>().unwrap(), Some(notice));
        let mut text = String::new();
        File::from(reader.take_fd().unwrap())
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text, "device");
        assert!(reader.take_fd().is_none());

        drop(helper);
        assert_eq!(reader.receive::<Notice>().unwrap(), None);
    }

    #[test]
    fn an_error_text_names_every_cause() {
        let cause = io::Error::other("disk full");
        let error = crate::linux::LinuxError::Setting {
            path: "/proc/x".into(),
            source: cause,
        };
        assert_eq!(error_text(&error), "cannot write /proc/x: disk full");
    }

    #[test]
    fn unknown_requests_are_refused() {
        let (hx, helper) = UnixStream::pair().unwrap();
        (&hx).write_all(b"{\"run\":\"rm\"}\n").unwrap();
        assert!(Reader::new(helper).receive::<Request>().is_err());
    }
}
