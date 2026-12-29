//! `[user@]host[:port]`

use std::fmt;
use std::str::FromStr;

/// Why a text names no SSH server.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseDestinationError {
    /// It holds an IPv6 address.
    #[error("IPv6 addresses are not supported: the server needs an IPv4 address")]
    Ipv6,
    /// What follows the colon is not a port.
    #[error("the port is not a number from 1 to 65535")]
    Port,
    /// The host is missing or has characters that no host has.
    #[error("expected [USER@]HOST[:PORT]")]
    Host,
    /// The user name could be taken for something else.
    #[error("the user name has characters that ssh does not take")]
    User,
}

/// An SSH server, and who to be there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination {
    /// `user@host` or `host`, as ssh takes it.
    pub target: String,
    /// The port, when it was given.
    pub port: Option<u16>,
}

impl FromStr for Destination {
    type Err = ParseDestinationError;

    fn from_str(text: &str) -> Result<Self, ParseDestinationError> {
        let (user, host) = match text.rsplit_once('@') {
            Some((user, host)) => (Some(user), host),
            None => (None, text),
        };
        if host.starts_with('[') || host.matches(':').count() > 1 {
            return Err(ParseDestinationError::Ipv6);
        }
        let (host, port) = match host.split_once(':') {
            Some((host, port)) => {
                let port = port.parse().ok().filter(|port| *port != 0);
                (host, Some(port.ok_or(ParseDestinationError::Port)?))
            }
            None => (host, None),
        };
        // ssh would take a leading dash for an option: docs/specs/SPEC-0002-ssh.md
        let plain = |part: &str| {
            !part.is_empty()
                && !part.starts_with('-')
                && part
                    .chars()
                    .all(|c| c.is_alphanumeric() || "._-+@\\".contains(c))
        };
        if !plain(host) || host.contains(['@', '\\']) {
            return Err(ParseDestinationError::Host);
        }
        if user.is_some_and(|user| !plain(user)) {
            return Err(ParseDestinationError::User);
        }
        let target = match user {
            Some(user) => format!("{user}@{host}"),
            None => host.to_string(),
        };
        Ok(Self { target, port })
    }
}

impl fmt::Display for Destination {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.port {
            Some(port) => write!(f, "{}:{port}", self.target),
            None => f.write_str(&self.target),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_prints() {
        for (text, target, port) in [
            ("vps", "vps", None),
            ("me@vps.example.com", "me@vps.example.com", None),
            ("me@203.0.113.1:2222", "me@203.0.113.1", Some(2222)),
            ("me@corp.example@vps", "me@corp.example@vps", None),
        ] {
            let parsed: Destination = text.parse().unwrap();
            assert_eq!((parsed.target.as_str(), parsed.port), (target, port));
            assert_eq!(parsed.to_string(), text);
        }
    }

    #[test]
    fn refuses_what_ssh_would_misread() {
        for text in [
            "",
            "@vps",
            "me@",
            "-oProxyCommand=x",
            "me@-x",
            "-x@vps",
            "vps:0",
            "vps:x",
            "vps:70000",
            "a b",
            "vps;ls",
            "$(ls)@vps",
            "::1",
            "[::1]:22",
            "me@fe80::1",
        ] {
            assert!(text.parse::<Destination>().is_err(), "{text:?}");
        }
    }
}
