//! What may leave the machine while the lock is on.

use std::net::{Ipv4Addr, SocketAddrV4};

use ipnet::Ipv4Net;
use serde::{Deserialize, Serialize};

/// Only networks inside these ranges can be allowed as local. What a
/// network says about itself is not trusted: a DHCP lease with a wide mask
/// would otherwise make public addresses "local".
pub const PRIVATE_RANGES: [Ipv4Net; 4] = [
    Ipv4Net::new_assert(Ipv4Addr::new(10, 0, 0, 0), 8),
    Ipv4Net::new_assert(Ipv4Addr::new(172, 16, 0, 0), 12),
    Ipv4Net::new_assert(Ipv4Addr::new(192, 168, 0, 0), 16),
    Ipv4Net::new_assert(Ipv4Addr::new(169, 254, 0, 0), 16),
];

/// Addresses of the tunnel itself come from here (RFC 2544, benchmarks).
pub const TUNNEL_RANGE: Ipv4Net = Ipv4Net::new_assert(Ipv4Addr::new(198, 18, 0, 0), 15);

/// What the user asked for. The root helper checks it again: it does not
/// trust the process that sends it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    /// The SSH server's pinned address.
    pub server: SocketAddrV4,
    /// Allow every connected private network.
    pub lan: bool,
    /// Allow these private networks, as far as they are connected.
    pub exclude: Vec<Ipv4Net>,
    /// Undo everything when hx dies, instead of keeping the lock.
    pub restore: bool,
}

impl Policy {
    /// Why this policy is refused, if it is.
    pub fn check(&self) -> Result<(), String> {
        let ip = self.server.ip();
        if ip.is_loopback()
            || ip.is_multicast()
            || ip.is_broadcast()
            || ip.octets()[0] == 0
            || TUNNEL_RANGE.contains(ip)
        {
            return Err(format!("{ip} cannot be the address of an SSH server"));
        }
        match self.server.port() {
            0 => return Err("port 0 cannot be reached".into()),
            53 => return Err("port 53 is reserved for DNS, which never leaves directly".into()),
            _ => {}
        }
        self.exclude.iter().try_for_each(|net| check_private(*net))
    }
}

/// Refuses a UDP port for the fast path that would open something else.
pub fn check_fast_path(port: u16) -> Result<(), String> {
    // Servers let users have ports from 1024 on. This also keeps DNS out.
    if port >= 1024 {
        Ok(())
    } else {
        Err(format!("UDP port {port} cannot be used for the fast path"))
    }
}

/// Refuses a network that is not completely inside a private range.
pub fn check_private(net: Ipv4Net) -> Result<(), String> {
    if PRIVATE_RANGES.iter().any(|range| range.contains(&net)) {
        Ok(())
    } else {
        let ranges = PRIVATE_RANGES.map(|range| range.to_string()).join(", ");
        Err(format!("{net} is not a private network: only {ranges}"))
    }
}

/// The addresses the packet filter lets through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Openings {
    pub server: SocketAddrV4,
    /// A UDP port of the server, once hx and the server have agreed on one.
    pub fast_path: Option<u16>,
    pub local: Vec<Ipv4Net>,
    /// Broadcast addresses inside `local`; they stay blocked.
    pub broadcast: Vec<Ipv4Addr>,
    /// Where DHCP requests may go, whether the network is allowed or not.
    pub dhcp: Vec<Ipv4Net>,
}

impl Openings {
    pub fn new(policy: &Policy, connected: &[Ipv4Net]) -> Openings {
        let private: Vec<Ipv4Net> = connected
            .iter()
            .flat_map(|net| PRIVATE_RANGES.iter().filter_map(|r| intersection(*net, *r)))
            .collect();
        let local = if policy.lan {
            private.clone()
        } else {
            let allowed = private.iter().flat_map(|net| {
                policy
                    .exclude
                    .iter()
                    .filter_map(|wanted| intersection(*net, *wanted))
            });
            allowed.collect()
        };
        let local = Ipv4Net::aggregate(&local);
        // The first address of a network is an old form of its broadcast
        // address. Networks of two addresses or one have neither.
        let mut broadcast: Vec<Ipv4Addr> = connected
            .iter()
            .filter(|net| net.prefix_len() <= 30)
            .flat_map(|net| [net.network(), net.broadcast()])
            .filter(|address| local.iter().any(|net| net.contains(address)))
            .collect();
        broadcast.sort_unstable();
        broadcast.dedup();
        let mut dhcp = vec![Ipv4Net::from(Ipv4Addr::BROADCAST)];
        dhcp.extend(Ipv4Net::aggregate(&private));
        Openings {
            server: policy.server,
            fast_path: None,
            local,
            broadcast,
            dhcp,
        }
    }

    /// Whether traffic to `address` may use the local network.
    pub fn allows_local(&self, address: Ipv4Addr) -> bool {
        self.local.iter().any(|net| net.contains(&address))
    }
}

/// The connected networks, or parts of them, that `--lan` does not open.
pub fn not_private(connected: &[Ipv4Net]) -> Vec<Ipv4Net> {
    let mut nets: Vec<Ipv4Net> = connected
        .iter()
        .filter(|net| check_private(**net).is_err())
        .map(Ipv4Net::trunc)
        .collect();
    nets.dedup();
    nets
}

/// Two networks are either disjoint or one contains the other.
fn intersection(a: Ipv4Net, b: Ipv4Net) -> Option<Ipv4Net> {
    if a.contains(&b) {
        Some(b.trunc())
    } else if b.contains(&a) {
        Some(a.trunc())
    } else {
        None
    }
}

#[cfg(test)]
pub mod samples {
    use super::*;

    pub fn nets(texts: &[&str]) -> Vec<Ipv4Net> {
        texts.iter().map(|text| text.parse().unwrap()).collect()
    }

    pub fn policy(lan: bool, exclude: &[&str]) -> Policy {
        Policy {
            server: "203.0.113.1:22".parse().unwrap(),
            lan,
            exclude: nets(exclude),
            restore: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::samples::{nets, policy};
    use super::*;

    fn local(policy: &Policy, connected: &[&str]) -> Vec<Ipv4Net> {
        Openings::new(policy, &nets(connected)).local
    }

    #[test]
    fn nothing_is_local_by_default() {
        let openings = Openings::new(&policy(false, &[]), &nets(&["192.168.1.62/24"]));
        assert!(openings.local.is_empty());
        assert!(openings.broadcast.is_empty());
        assert_eq!(
            openings.dhcp,
            nets(&["255.255.255.255/32", "192.168.1.0/24"])
        );
    }

    #[test]
    fn lan_opens_connected_private_networks_only() {
        let lan = policy(true, &[]);
        assert_eq!(
            local(
                &lan,
                &[
                    "192.168.1.62/24",
                    "10.1.2.3/16",
                    "100.64.3.4/10",
                    "8.8.8.1/24"
                ]
            ),
            nets(&["10.1.0.0/16", "192.168.1.0/24"])
        );
    }

    #[test]
    fn a_wide_mask_does_not_open_public_addresses() {
        let openings = Openings::new(&policy(true, &[]), &nets(&["8.1.2.3/5"]));
        assert_eq!(openings.local, nets(&["10.0.0.0/8"]));
        assert_eq!(openings.dhcp, nets(&["255.255.255.255/32", "10.0.0.0/8"]));
        assert!(!openings.allows_local("8.8.8.8".parse().unwrap()));
        assert_eq!(local(&policy(true, &[]), &["8.8.8.8/0"]).len(), 4);
        assert_eq!(
            not_private(&nets(&["8.1.2.3/5", "10.0.0.1/8"])),
            nets(&["8.0.0.0/5"])
        );
    }

    #[test]
    fn exclude_opens_a_network_only_where_it_is_connected() {
        let connected = ["192.168.1.62/24", "10.1.2.3/16"];
        assert_eq!(
            local(&policy(false, &["192.168.0.0/16"]), &connected),
            nets(&["192.168.1.0/24"])
        );
        assert_eq!(
            local(&policy(false, &["10.1.7.0/24"]), &connected),
            nets(&["10.1.7.0/24"])
        );
        assert!(local(&policy(false, &["172.16.0.0/12"]), &connected).is_empty());
    }

    #[test]
    fn broadcast_addresses_stay_closed() {
        let openings = Openings::new(&policy(true, &[]), &nets(&["192.168.1.62/24"]));
        let expected: Vec<Ipv4Addr> = vec![
            "192.168.1.0".parse().unwrap(),
            "192.168.1.255".parse().unwrap(),
        ];
        assert_eq!(openings.broadcast, expected);
        let one = Openings::new(&policy(true, &[]), &nets(&["192.168.1.62/32"]));
        assert!(one.broadcast.is_empty(), "a single address is no broadcast");
        let part = policy(false, &["192.168.1.7/32"]);
        let openings = Openings::new(&part, &nets(&["192.168.1.62/24"]));
        assert!(openings.broadcast.is_empty());
    }

    #[test]
    fn the_helper_refuses_what_hx_should_not_send() {
        assert_eq!(policy(true, &["10.0.0.0/8"]).check(), Ok(()));
        for exclude in ["8.8.8.0/24", "0.0.0.0/0", "100.64.0.0/10", "172.0.0.0/8"] {
            assert!(policy(false, &[exclude]).check().is_err(), "{exclude}");
        }
        for server in [
            "127.0.0.1:22",
            "0.0.0.0:22",
            "224.0.0.1:22",
            "198.18.0.2:22",
            "1.2.3.4:0",
            "1.2.3.4:53",
        ] {
            let bad = Policy {
                server: server.parse().unwrap(),
                ..policy(false, &[])
            };
            assert!(bad.check().is_err(), "{server}");
        }
    }
}
