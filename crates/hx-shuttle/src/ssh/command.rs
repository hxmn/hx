//! The command line of ssh.

use std::net::SocketAddrV4;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::Destination;

/// The hidden subcommand that connects ssh to the server.
pub const DIAL_SUBCOMMAND: &str = "__shuttle-dial";

const ALIVE_INTERVAL: u64 = 5;

/// ssh cannot be told to run hx from where it is installed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("cannot be run from {}", .0.display())]
pub struct UnusablePathError(pub PathBuf);

/// Everything that decides about ssh's arguments.
#[derive(Debug, Clone)]
pub struct SshCommand<'a> {
    /// The server as the user typed it.
    pub destination: &'a Destination,
    /// The pinned address. ssh does not connect itself: `hx __shuttle-dial`
    /// does, past the tunnel and without DNS.
    pub server: SocketAddrV4,
    /// This program.
    pub hx: &'a Path,
    /// The TUN device, once there is one.
    pub tun: Option<&'a str>,
    /// When ssh may give up on a silent server.
    pub dead_after: Duration,
    /// Never ask for a password or anything else.
    pub batch: bool,
    /// See [`super::config::SshConfig::known_options`].
    pub newer_options: &'a [&'static str],
    /// What runs on the server.
    pub remote: &'a str,
}

impl SshCommand<'_> {
    /// The arguments for ssh.
    ///
    /// # Errors
    ///
    /// Fails when the path of hx has characters that ssh or a shell would
    /// change.
    pub fn arguments(&self) -> Result<Vec<String>, UnusablePathError> {
        let count = self.dead_after.as_secs().div_ceil(ALIVE_INTERVAL).max(1);
        let mut options = vec![
            format!("ProxyCommand={}", self.proxy_command()?),
            "ControlMaster=no".into(),
            "ControlPath=none".into(),
            "ClearAllForwardings=yes".into(),
            "ForwardAgent=no".into(),
            "ForwardX11=no".into(),
            "PermitLocalCommand=no".into(),
            "RemoteCommand=none".into(),
            format!("ServerAliveInterval={ALIVE_INTERVAL}"),
            // ssh must not give up before the watchdog: docs/adrs/ADR-0010-shuttle-server-helper-and-transport.md
            format!("ServerAliveCountMax={count}"),
        ];
        if self.batch {
            options.push("BatchMode=yes".into());
        }
        options.extend(self.newer_options.iter().map(ToString::to_string));
        let mut arguments = vec!["-T".to_string()];
        for option in options {
            arguments.extend(["-o".into(), option]);
        }
        if let Some(port) = self.destination.port {
            arguments.extend(["-p".into(), port.to_string()]);
        }
        arguments.extend([
            "--".into(),
            self.destination.target.clone(),
            self.remote.into(),
        ]);
        Ok(arguments)
    }

    // ssh expands % and hands the rest to a shell: docs/specs/SPEC-0002-ssh.md
    fn proxy_command(&self) -> Result<String, UnusablePathError> {
        let hx = self
            .hx
            .to_str()
            .filter(|path| !path.contains(['\'', '\\', '\n']));
        let hx = hx.ok_or_else(|| UnusablePathError(self.hx.to_path_buf()))?;
        let hx = hx.replace('%', "%%");
        let (ip, port) = (self.server.ip(), self.server.port());
        let tun = self.tun.unwrap_or("-");
        Ok(format!("'{hx}' {DIAL_SUBCOMMAND} {ip} {port} {tun}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(change: impl FnOnce(&mut SshCommand)) -> Result<Vec<String>, UnusablePathError> {
        let destination: Destination = "me@vps:2222".parse().unwrap();
        let mut command = SshCommand {
            destination: &destination,
            server: "203.0.113.1:2222".parse().unwrap(),
            hx: Path::new("/opt/100% hx/hx"),
            tun: None,
            dead_after: Duration::from_secs(15),
            batch: false,
            newer_options: &[],
            remote: "true",
        };
        change(&mut command);
        command.arguments()
    }

    #[test]
    fn the_first_connection_may_ask() {
        let args = arguments(|_| {}).unwrap();
        let line = args.join(" ");
        assert!(
            line.contains(
                "-o ProxyCommand='/opt/100%% hx/hx' __shuttle-dial 203.0.113.1 2222 - -o"
            )
        );
        assert!(line.contains("ServerAliveCountMax=3 "));
        assert!(line.contains("RemoteCommand=none"));
        assert!(!line.contains("BatchMode") && !line.contains("StdinNull"));
        assert_eq!(
            args[args.len() - 5..],
            ["-p", "2222", "--", "me@vps", "true"]
        );
    }

    #[test]
    fn a_reconnect_never_asks() {
        let line = arguments(|command| {
            command.batch = true;
            command.tun = Some("utun9");
            command.dead_after = Duration::from_secs(61);
            command.newer_options = &["StdinNull=no"];
        })
        .unwrap()
        .join(" ");
        for part in ["BatchMode=yes", "2222 utun9", "CountMax=13", "StdinNull=no"] {
            assert!(line.contains(part), "{part}");
        }
    }

    #[test]
    fn a_path_that_cannot_be_quoted_is_refused() {
        assert!(arguments(|command| command.hx = Path::new("/it's/hx")).is_err());
    }
}
