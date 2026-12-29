//! Applies the lock on Linux: nftables, iproute2 and systemd-resolved.

use std::io;
use std::net::Ipv4Addr;

use crate::journal::Change;
use crate::nft;
use crate::policy::Openings;
use crate::system::{System, ToolError};

const INTERFACES_DIR: &str = "/sys/class/net";
const SETTINGS_DIR: &str = "/proc/sys/net/ipv4/conf";

/// Why the lock could not be set up or undone on Linux.
#[derive(Debug, thiserror::Error)]
pub enum LinuxError {
    /// A tool is missing or failed.
    #[error(transparent)]
    Tool(#[from] ToolError),
    /// A setting of the kernel cannot be changed.
    #[error("cannot write {path}")]
    Setting {
        /// The file of the setting.
        path: String,
        /// What the system reported.
        source: io::Error,
    },
}

/// Replaces the rules of the lock in one step.
///
/// # Errors
///
/// Fails when nft is missing or refuses the rules. The old ones then stay.
pub fn load_filter(
    system: &mut dyn System,
    openings: &Openings,
    tun: &str,
    resolver: Ipv4Addr,
) -> Result<(), ToolError> {
    let rules = nft::rules(openings, tun, resolver);
    system.run("nft", &["-f", "-"], &rules).map(|_| ())
}

/// The filter as the kernel holds it.
///
/// # Errors
///
/// Fails when nft is missing or the table is gone.
pub fn read_filter(system: &mut dyn System) -> Result<String, ToolError> {
    let args = ["list", "table", "inet", nft::TABLE];
    system.run("nft", &args, "").map(|output| output.stdout)
}

/// The commands that lead all traffic into the tunnel.
#[must_use]
pub fn route_commands(tun: &str) -> Vec<String> {
    let v4 = ["0.0.0.0/1", "128.0.0.0/1"].map(|net| format!("ip route add {net} dev {tun}"));
    let v6 = ["::/1", "8000::/1"].map(|net| format!("ip -6 route add {net} dev {tun}"));
    v4.into_iter().chain(v6).collect()
}

/// The commands that point systemd-resolved at the tunnel, where it runs.
#[must_use]
pub fn dns_commands(tun: &str, resolver: Ipv4Addr) -> Vec<String> {
    vec![
        format!("resolvectl dns {tun} {resolver}"),
        format!("resolvectl domain {tun} ~."),
        format!("resolvectl default-route {tun} yes"),
        format!("resolvectl dnsovertls {tun} no"),
        "resolvectl flush-caches".to_string(),
    ]
}

/// Whether systemd-resolved answers the lookups of this machine.
pub fn uses_resolved(system: &mut dyn System) -> bool {
    system.has_tool("resolvectl") && system.run("resolvectl", &["status"], "").is_ok()
}

/// The reverse path filters that would drop the answers of the SSH server,
/// with their present values.
pub fn read_strict_filters(system: &dyn System) -> Vec<Change> {
    let value = |name: &str| {
        let text = system.read(&rp_filter_path(name)).unwrap_or_default();
        text.trim().to_string()
    };
    // The higher value of "all" and the interface counts: docs/specs/SPEC-0005-linux.md
    let all = value("all");
    if all == "2" {
        return Vec::new();
    }
    let mut interfaces = system.list(INTERFACES_DIR);
    interfaces.sort_unstable();
    interfaces
        .into_iter()
        .filter(|interface| interface != "lo")
        .filter_map(|interface| {
            let was = value(&interface);
            let strict = was == "1" || (all == "1" && was == "0");
            strict.then_some(Change::RpFilter { interface, was })
        })
        .collect()
}

/// Lets answers of the SSH server in through `interface`.
///
/// # Errors
///
/// Fails when the setting cannot be written.
pub fn loosen_rp_filter(system: &mut dyn System, interface: &str) -> Result<(), LinuxError> {
    write_setting(system, interface, "2")
}

fn write_setting(system: &mut dyn System, interface: &str, value: &str) -> Result<(), LinuxError> {
    let path = rp_filter_path(interface);
    system
        .write(&path, &format!("{value}\n"))
        .map_err(|source| LinuxError::Setting { path, source })
}

fn rp_filter_path(interface: &str) -> String {
    format!("{SETTINGS_DIR}/{interface}/rp_filter")
}

/// Undoes one change. What is gone already is no error.
///
/// # Errors
///
/// Fails when a tool does, or when a setting cannot be written.
pub fn undo(system: &mut dyn System, change: &Change) -> Result<(), LinuxError> {
    match change {
        Change::Filter => {
            // Deleting a table that does not exist fails: docs/specs/SPEC-0005-linux.md
            let table = nft::TABLE;
            let input = format!("table inet {table}\ndelete table inet {table}\n");
            system.run("nft", &["-f", "-"], &input)?;
            Ok(())
        }
        // Routes and DNS settings disappear with the device: docs/specs/SPEC-0005-linux.md
        Change::Tunnel(tun) if system.list(INTERFACES_DIR).contains(tun) => {
            system.run("ip", &["link", "del", tun], "")?;
            Ok(())
        }
        Change::RpFilter { interface, was } if system.list(INTERFACES_DIR).contains(interface) => {
            write_setting(system, interface, was)
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::fake::FakeSystem;

    fn settings(values: &[(&str, &str)]) -> FakeSystem {
        let mut system = FakeSystem::default();
        for (name, value) in values {
            system
                .files
                .insert(rp_filter_path(name), format!("{value}\n"));
            if *name != "all" {
                system
                    .files
                    .insert(format!("{INTERFACES_DIR}/{name}/type"), "1\n".into());
            }
        }
        system
    }

    fn change(interface: &str, was: &str) -> Change {
        Change::RpFilter {
            interface: interface.into(),
            was: was.into(),
        }
    }

    #[test]
    fn only_strict_filters_are_loosened() {
        let system = settings(&[
            ("all", "0"),
            ("lo", "1"),
            ("eth0", "1"),
            ("wlan0", "2"),
            ("eth1", "0"),
        ]);
        assert_eq!(read_strict_filters(&system), [change("eth0", "1")]);
        let system = settings(&[("all", "1"), ("eth0", "0"), ("wlan0", "2")]);
        assert_eq!(read_strict_filters(&system), [change("eth0", "0")]);
        let system = settings(&[("all", "2"), ("eth0", "1")]);
        assert_eq!(read_strict_filters(&system), []);
    }

    #[test]
    fn undo_skips_what_is_gone() {
        let mut system = settings(&[("all", "0"), ("eth0", "2")]);
        undo(&mut system, &Change::Tunnel("hxtun0".into())).unwrap();
        undo(&mut system, &change("usb0", "1")).unwrap();
        assert_eq!(system.log, Vec::<String>::new());
        undo(&mut system, &change("eth0", "1")).unwrap();
        assert_eq!(
            system.log,
            ["write /proc/sys/net/ipv4/conf/eth0/rp_filter 1"]
        );
    }
}
