//! What is checked before anything changes.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs};
use std::process::Command;

use hx_shuttle_root::journal::Journal;
use hx_shuttle_root::lock::Os;
use hx_shuttle_root::policy::{Openings, Policy};
use hx_shuttle_root::system::{System, ToolError};
use ipnet::Ipv4Net;
use rustix::process::{Pid, test_kill_process};

use crate::ssh::Destination;
use crate::ssh::config::{self, SshConfig, SshConfigError};

/// Why the server cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum PreflightError {
    /// There is no ssh.
    #[error("cannot run ssh")]
    NoSsh(#[source] io::Error),
    /// ssh does not take the destination, or its configuration is broken.
    #[error("ssh -G: {0}")]
    Refused(String),
    /// The configuration asks for something that hx cannot do.
    #[error(transparent)]
    Config(#[from] SshConfigError),
    /// The name of the server has no address.
    #[error("cannot resolve {host}")]
    Resolve {
        /// The name of the server.
        host: String,
        /// What the resolver reported.
        source: io::Error,
    },
    /// The server has only IPv6 addresses.
    #[error("{0} has no IPv4 address")]
    NoIpv4(String),
    /// The route to the server cannot be read.
    #[error(transparent)]
    Tool(#[from] ToolError),
    /// The server is the machine that hx runs on.
    #[error("{0} is this computer")]
    ThisComputer(Ipv4Addr),
    /// The lock would cut the way to the server.
    #[error(
        "{server} is reached through the VPN on {interface}, which the lock would cut: \
         disconnect it first"
    )]
    OtherVpn {
        /// The address of the server.
        server: Ipv4Addr,
        /// The interface of the VPN.
        interface: String,
    },
}

/// What an earlier run left behind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviousRun {
    /// The lock is off.
    Nothing,
    /// The same server: connect to this address under the old lock.
    Resume(SocketAddrV4),
    /// The machine is locked for another server.
    Other(String),
    /// hx shuttle runs right now.
    Running,
}

/// Reads what the last run wrote about itself.
///
/// # Errors
///
/// Fails when there is a state file that cannot be read.
pub fn read_previous_run(journal: &Journal, host: &str) -> io::Result<PreviousRun> {
    let Some(state) = journal.read()? else {
        return Ok(PreviousRun::Nothing);
    };
    Ok(if !state.orphaned && is_alive(state.pid) {
        PreviousRun::Running
    } else if state.host == host {
        PreviousRun::Resume(state.server)
    } else {
        PreviousRun::Other(state.host)
    })
}

/// Whether the user wrote `sudo hx shuttle`.
#[must_use]
pub fn is_under_sudo() -> bool {
    rustix::process::geteuid().is_root()
        && std::env::var_os("SUDO_UID").is_some_and(|uid| uid != "0")
}

fn is_alive(pid: i32) -> bool {
    // The helper runs as root, so a signal to it is not permitted: docs/specs/SPEC-0007-shuttle-root.md
    Pid::from_raw(pid).is_some_and(|pid| test_kill_process(pid) != Err(rustix::io::Errno::SRCH))
}

/// The lock would cut the SSH session that hx was started from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutSession {
    /// The client's address, as sshd wrote it.
    pub client: String,
    /// What `--exclude` has to allow to keep the session, where it can.
    pub exclude: Option<Ipv4Net>,
}

/// Refuses to cut the SSH session that hx was started from. After a crash
/// nobody could reach the machine to unlock it. `connected` are the networks
/// of this machine.
///
/// # Errors
///
/// Fails when no opening of `policy` covers the client of the session.
pub fn check_ssh_session(
    ssh_connection: Option<&str>,
    policy: &Policy,
    connected: &[Ipv4Net],
) -> Result<(), CutSession> {
    let Some(connection) = ssh_connection.filter(|text| !text.is_empty()) else {
        return Ok(());
    };
    let client = connection.split(' ').next().unwrap_or_default();
    let address = match client.parse() {
        Ok(IpAddr::V4(address)) => Some(address),
        Ok(IpAddr::V6(address)) => address.to_ipv4_mapped(),
        Err(_) => None,
    };
    let allowed_by = |policy: &Policy| {
        let openings = Openings::new(policy, connected);
        address.filter(|address| openings.allows_local(*address))
    };
    if allowed_by(policy).is_some() {
        return Ok(());
    }
    let lan = Policy {
        lan: true,
        ..policy.clone()
    };
    Err(CutSession {
        client: client.into(),
        exclude: allowed_by(&lan).map(Ipv4Net::from),
    })
}

/// Reads ssh's configuration of the destination.
///
/// # Errors
///
/// Fails when ssh is missing or refuses the destination, and when hx cannot
/// work with the configuration.
pub fn read_ssh_config(destination: &Destination) -> Result<SshConfig, PreflightError> {
    let mut command = Command::new("ssh");
    command.arg("-G");
    if let Some(port) = destination.port {
        command.args(["-p", &port.to_string()]);
    }
    let output = command
        .args(["--", &destination.target])
        .output()
        .map_err(PreflightError::NoSsh)?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(PreflightError::Refused(message));
    }
    Ok(config::parse(&String::from_utf8_lossy(&output.stdout))?)
}

/// The IPv4 address that is pinned: while disconnected there is no DNS.
///
/// # Errors
///
/// Fails when the name has no IPv4 address.
pub fn resolve_server(config: &SshConfig) -> Result<SocketAddrV4, PreflightError> {
    let host = &config.hostname;
    let addresses = (host.as_str(), config.port)
        .to_socket_addrs()
        .map_err(|source| PreflightError::Resolve {
            host: host.clone(),
            source,
        })?;
    let v4 = addresses.into_iter().find_map(|address| match address {
        SocketAddr::V4(address) => Some(address),
        SocketAddr::V6(_) => None,
    });
    v4.ok_or_else(|| PreflightError::NoIpv4(host.clone()))
}

/// Refuses a server that is reached through another VPN: the lock would cut
/// that VPN, and the server with it.
///
/// # Errors
///
/// Fails when the server is this machine or behind another VPN, and when the
/// route cannot be read.
pub fn check_route(system: &mut dyn System, server: Ipv4Addr) -> Result<(), PreflightError> {
    let address = server.to_string();
    let (interface, tunnel) = match Os::CURRENT {
        Os::Linux => {
            let output = system.run("ip", &["-4", "route", "get", &address], "")?;
            let interface = word_after(&output.stdout, "dev");
            let path = format!("/sys/class/net/{interface}/type");
            // 512 is PPP, 65534 a TUN device: docs/specs/SPEC-0005-linux.md
            let kind = system.read(&path).unwrap_or_default();
            let tunnel = matches!(kind.trim(), "512" | "65534");
            (interface, tunnel)
        }
        Os::MacOs => {
            let output = system.run("route", &["-n", "get", &address], "")?;
            let interface = word_after(&output.stdout, "interface:");
            let tunnel = ["utun", "ipsec", "ppp", "gif", "stf"]
                .iter()
                .any(|name| interface.starts_with(name));
            (interface, tunnel)
        }
    };
    if interface == "lo" || interface == "lo0" {
        Err(PreflightError::ThisComputer(server))
    } else if tunnel {
        Err(PreflightError::OtherVpn { server, interface })
    } else {
        Ok(())
    }
}

fn word_after(text: &str, name: &str) -> String {
    let mut words = text.split_whitespace().skip_while(|word| *word != name);
    words.nth(1).unwrap_or_default().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hx_shuttle_root::journal::LockState;

    fn check(connection: Option<&str>, lan: bool) -> Result<(), CutSession> {
        let policy = Policy {
            server: "203.0.113.1:22".parse().unwrap(),
            lan,
            exclude: vec!["172.16.0.0/16".parse().unwrap()],
            restore: false,
        };
        check_ssh_session(connection, &policy, &["192.168.1.62/24".parse().unwrap()])
    }

    #[test]
    fn an_ssh_session_must_survive_the_lock() {
        let check = |connection, lan| check(connection, lan).is_ok();
        assert!(check(None, false));
        assert!(check(Some(""), false));
        assert!(!check(Some("192.168.1.5 5000 192.168.1.62 22"), false));
        assert!(check(Some("192.168.1.5 5000 192.168.1.62 22"), true));
        assert!(check(
            Some("::ffff:192.168.1.5 5000 ::ffff:192.168.1.62 22"),
            true
        ));
        assert!(!check(Some("198.51.100.7 5000 192.168.1.62 22"), true));
        assert!(!check(Some("fe80::1%en0 5000 fe80::2%en0 22"), true));
        assert!(!check(Some("UNKNOWN 65535 UNKNOWN 65535"), true));
    }

    #[test]
    fn an_exclude_is_only_suggested_where_it_keeps_the_session() {
        let exclude = |client: &str, lan| {
            let connection = format!("{client} 5000 192.168.1.62 22");
            check(Some(&connection), lan).unwrap_err().exclude
        };
        let net = "192.168.1.5/32".parse().unwrap();
        assert_eq!(exclude("192.168.1.5", false), Some(net));
        assert_eq!(exclude("::ffff:192.168.1.5", false), Some(net));
        let policy = Policy {
            server: "203.0.113.1:22".parse().unwrap(),
            lan: false,
            exclude: vec![net],
            restore: false,
        };
        let connected = ["192.168.1.62/24".parse().unwrap()];
        let connection = Some("192.168.1.5 5000 192.168.1.62 22");
        assert_eq!(check_ssh_session(connection, &policy, &connected), Ok(()));
        for client in ["172.16.109.6", "198.51.100.7", "fe80::1%en0"] {
            assert_eq!(exclude(client, true), None, "{client}");
        }
    }

    #[test]
    fn a_crashed_run_is_resumed_for_the_same_host_only() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::new(tmp.path());
        assert_eq!(
            read_previous_run(&journal, "me@vps").unwrap(),
            PreviousRun::Nothing
        );
        let mut state = LockState {
            host: "me@vps".into(),
            server: "203.0.113.1:22".parse().unwrap(),
            pid: rustix::process::getpid().as_raw_nonzero().get(),
            orphaned: true,
            changes: vec![],
        };
        journal.write(&state).unwrap();
        assert_eq!(
            read_previous_run(&journal, "me@vps").unwrap(),
            PreviousRun::Resume(state.server)
        );
        assert_eq!(
            read_previous_run(&journal, "vps").unwrap(),
            PreviousRun::Other("me@vps".into())
        );
        state.orphaned = false;
        journal.write(&state).unwrap();
        assert_eq!(
            read_previous_run(&journal, "me@vps").unwrap(),
            PreviousRun::Running
        );
        state.pid = i32::MAX;
        journal.write(&state).unwrap();
        assert_eq!(
            read_previous_run(&journal, "me@vps").unwrap(),
            PreviousRun::Resume(state.server)
        );
    }

    #[test]
    fn the_word_after_a_name_is_found() {
        let route = "1.1.1.1 via 192.168.1.1 dev eth0 src 192.168.1.62 uid 501";
        assert_eq!(word_after(route, "dev"), "eth0");
        assert_eq!(word_after(route, "interface:"), "");
    }
}
