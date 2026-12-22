//! What is checked before anything changes.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs};
use std::process::Command;

use hx_shuttle_root::journal::Journal;
use hx_shuttle_root::lock::Os;
use hx_shuttle_root::policy::{Openings, Policy, check_private};
use hx_shuttle_root::system::System;
use ipnet::Ipv4Net;
use rustix::process::{Pid, test_kill_process};

use crate::ssh::Destination;
use crate::ssh::config::{self, SshConfig};

/// What an earlier run left behind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Previous {
    Nothing,
    /// The same server: connect to this address under the old lock.
    Resume(SocketAddrV4),
    /// The machine is locked for another server.
    Other(String),
    /// hx shuttle runs right now.
    Running,
}

pub fn previous(journal: &Journal, host: &str) -> io::Result<Previous> {
    let Some(state) = journal.read()? else {
        return Ok(Previous::Nothing);
    };
    Ok(if !state.orphaned && is_alive(state.pid) {
        Previous::Running
    } else if state.host == host {
        Previous::Resume(state.server)
    } else {
        Previous::Other(state.host)
    })
}

/// Whether the user wrote `sudo hx shuttle`.
pub fn under_sudo() -> bool {
    rustix::process::geteuid().is_root()
        && std::env::var_os("SUDO_UID").is_some_and(|uid| uid != "0")
}

fn is_alive(pid: i32) -> bool {
    // A process of root answers with "not permitted".
    Pid::from_raw(pid).is_some_and(|pid| test_kill_process(pid) != Err(rustix::io::Errno::SRCH))
}

/// Refuses to cut the SSH session that hx was started from. After a crash
/// nobody could reach the machine to unlock it. `connected` are the networks
/// of this machine.
pub fn check_ssh_session(
    ssh_connection: Option<&str>,
    policy: &Policy,
    connected: &[Ipv4Net],
) -> Result<(), String> {
    let Some(connection) = ssh_connection.filter(|text| !text.is_empty()) else {
        return Ok(());
    };
    let client = connection.split(' ').next().unwrap_or_default();
    let address = match client.parse() {
        Ok(IpAddr::V4(address)) => Some(address),
        Ok(IpAddr::V6(address)) => address.to_ipv4_mapped(),
        Err(_) => None,
    };
    if address.is_some_and(|address| Openings::new(policy, connected).allows_local(address)) {
        return Ok(());
    }
    let tip = ssh_session_tip(address, policy, connected);
    Err(format!(
        "this is an SSH session from {client}, which the lock would cut\n\n  tip: {tip}"
    ))
}

/// What to do about a session that the lock would cut. The flags are only
/// recommended where they help.
fn ssh_session_tip(address: Option<Ipv4Addr>, policy: &Policy, connected: &[Ipv4Net]) -> String {
    let elsewhere = "run hx shuttle in a terminal on the machine's own screen, or connect with \
                     ssh over IPv4 from its local network and add --lan";
    let Some(address) = address.filter(|address| check_private((*address).into()).is_ok()) else {
        return elsewhere.into();
    };
    let lan = Policy {
        lan: true,
        ..policy.clone()
    };
    if Openings::new(&lan, connected).allows_local(address) {
        format!("add --lan, or --exclude {address}/32 to keep only this address reachable")
    } else {
        format!(
            "--lan and --exclude cannot allow {address}: it is behind a VPN or a router, not on \
             a network that this machine is directly connected to\n  tip: {elsewhere}"
        )
    }
}

/// Reads ssh's configuration of the destination. The inner error is about
/// what the configuration says.
pub fn ssh_config(destination: &Destination) -> Result<Result<SshConfig, String>, String> {
    let mut command = Command::new("ssh");
    command.arg("-G");
    if let Some(port) = destination.port {
        command.args(["-p", &port.to_string()]);
    }
    let output = command
        .args(["--", &destination.target])
        .output()
        .map_err(|err| format!("cannot run ssh: {err}"))?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format!("ssh -G: {message}"));
    }
    Ok(config::parse(&String::from_utf8_lossy(&output.stdout)))
}

/// The IPv4 address that is pinned: while disconnected there is no DNS.
pub fn resolve(config: &SshConfig) -> Result<SocketAddrV4, String> {
    let host = &config.hostname;
    let addresses = (host.as_str(), config.port)
        .to_socket_addrs()
        .map_err(|err| format!("cannot resolve {host}: {err}"))?;
    let v4 = addresses.into_iter().find_map(|address| match address {
        SocketAddr::V4(address) => Some(address),
        SocketAddr::V6(_) => None,
    });
    v4.ok_or_else(|| format!("{host} has no IPv4 address"))
}

/// Refuses a server that is reached through another VPN: the lock would cut
/// that VPN, and the server with it.
pub fn check_route(system: &mut dyn System, server: Ipv4Addr) -> Result<(), String> {
    let server = server.to_string();
    let (interface, tunnel) = match Os::CURRENT {
        Os::Linux => {
            let output = system.run("ip", &["-4", "route", "get", &server], "")?;
            let interface = word_after(&output.stdout, "dev");
            let path = format!("/sys/class/net/{interface}/type");
            // 1 is Ethernet and Wi-Fi; 512 is PPP, 65534 a TUN device.
            let kind = system.read(&path).unwrap_or_default();
            let tunnel = matches!(kind.trim(), "512" | "65534");
            (interface, tunnel)
        }
        Os::MacOs => {
            let output = system.run("route", &["-n", "get", &server], "")?;
            let interface = word_after(&output.stdout, "interface:");
            let tunnel = ["utun", "ipsec", "ppp", "gif", "stf"]
                .iter()
                .any(|name| interface.starts_with(name));
            (interface, tunnel)
        }
    };
    if interface == "lo" || interface == "lo0" {
        Err(format!("{server} is this computer"))
    } else if tunnel {
        Err(format!(
            "{server} is reached through the VPN on {interface}, which the lock would cut: \
             disconnect it first"
        ))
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
    use hx_shuttle_root::journal::State;

    fn check(connection: Option<&str>, lan: bool) -> Result<(), String> {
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
    fn a_refused_ssh_session_gets_advice_that_helps() {
        let refused = |client: &str, lan| {
            check(Some(&format!("{client} 5000 192.168.1.62 22")), lan).unwrap_err()
        };
        let connected = refused("192.168.1.5", false);
        assert!(connected.contains("add --lan, or --exclude 192.168.1.5/32"));
        // Allowed by both flags, but not connected: a VPN, for example.
        let vpn = refused("172.16.109.6", true);
        assert!(vpn.contains("--lan and --exclude cannot allow 172.16.109.6"));
        assert!(vpn.contains("the machine's own screen"));
        for client in ["198.51.100.7", "fe80::1%en0"] {
            let message = refused(client, true);
            assert!(message.contains("the machine's own screen"), "{message}");
            assert!(!message.contains("--exclude"), "{message}");
        }
    }

    #[test]
    fn a_crashed_run_is_resumed_for_the_same_host_only() {
        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::new(tmp.path());
        assert_eq!(previous(&journal, "me@vps").unwrap(), Previous::Nothing);
        let mut state = State {
            host: "me@vps".into(),
            server: "203.0.113.1:22".parse().unwrap(),
            pid: std::process::id() as i32,
            orphaned: true,
            changes: vec![],
        };
        journal.write(&state).unwrap();
        assert_eq!(
            previous(&journal, "me@vps").unwrap(),
            Previous::Resume(state.server)
        );
        assert_eq!(
            previous(&journal, "vps").unwrap(),
            Previous::Other("me@vps".into())
        );
        state.orphaned = false;
        journal.write(&state).unwrap();
        assert_eq!(previous(&journal, "me@vps").unwrap(), Previous::Running);
        // A helper that was killed leaves its lock behind too.
        state.pid = i32::MAX;
        journal.write(&state).unwrap();
        assert_eq!(
            previous(&journal, "me@vps").unwrap(),
            Previous::Resume(state.server)
        );
    }

    #[test]
    fn words() {
        let route = "1.1.1.1 via 192.168.1.1 dev eth0 src 192.168.1.62 uid 501";
        assert_eq!(word_after(route, "dev"), "eth0");
        assert_eq!(word_after(route, "interface:"), "");
    }
}
