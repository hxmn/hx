//! Interfaces and routes, read from the output of system tools.

use std::net::Ipv4Addr;

use ipnet::Ipv4Net;

use crate::lock::Os;
use crate::system::{System, ToolError};

/// An IPv4 address of an interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    /// The name of the interface.
    pub interface: String,
    /// The address with the size of its network.
    pub network: Ipv4Net,
    /// The other end of a tunnel, not a network.
    pub point_to_point: bool,
}

/// Reads `ip -o -4 addr show`.
#[must_use]
pub fn parse_ip_addr(text: &str) -> Vec<Address> {
    let line = |line: &str| {
        let mut words = line.split_whitespace().skip(1);
        let interface = words.next()?.to_string();
        let mut words = words.skip_while(|word| *word != "inet").skip(1);
        let first = words.next()?;
        let peer = (words.next() == Some("peer"))
            .then(|| words.next())
            .flatten();
        let net = match peer {
            Some(_) => Ipv4Net::from(first.parse::<Ipv4Addr>().ok()?),
            None => first.parse().ok()?,
        };
        Some(Address {
            interface,
            network: net,
            point_to_point: peer.is_some(),
        })
    };
    text.lines().filter_map(line).collect()
}

/// Reads `ifconfig` of macOS.
pub fn parse_ifconfig(text: &str) -> Vec<Address> {
    let mut addresses = Vec::new();
    let mut interface = "";
    let mut point_to_point = false;
    for line in text.lines() {
        if !line.starts_with(char::is_whitespace) {
            interface = line.split(':').next().unwrap_or_default();
            point_to_point = line.contains("POINTOPOINT");
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.first() != Some(&"inet") {
            continue;
        }
        let address = words.get(1).and_then(|word| word.parse().ok());
        let mask = words
            .iter()
            .skip_while(|word| **word != "netmask")
            .nth(1)
            .and_then(|mask| u32::from_str_radix(mask.strip_prefix("0x")?, 16).ok())
            .map(Ipv4Addr::from);
        if let (Some(address), Some(mask)) = (address, mask)
            && let Ok(net) = Ipv4Net::with_netmask(address, mask)
        {
            addresses.push(Address {
                interface: interface.to_string(),
                network: net,
                point_to_point,
            });
        }
    }
    addresses
}

/// The networks this machine is connected to. Loopback and tunnels are not
/// among them.
#[must_use]
pub fn connected_networks(addresses: &[Address]) -> Vec<Ipv4Net> {
    addresses
        .iter()
        .filter(|a| !a.point_to_point && !a.network.addr().is_loopback())
        .filter(|a| !crate::policy::TUNNEL_RANGE.contains(&a.network))
        .map(|a| a.network)
        .collect()
}

/// A route to a network through an interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    /// Where the route leads to.
    pub network: Ipv4Net,
    /// The interface it goes through.
    pub interface: String,
    /// Lower wins among routes to the same network.
    pub metric: u32,
}

/// Reads `ip -4 route show`.
#[must_use]
pub fn parse_ip_route(text: &str) -> Vec<Route> {
    let line = |line: &str| {
        let words: Vec<&str> = line.split_whitespace().collect();
        let net = match *words.first()? {
            "default" => Ipv4Net::default(),
            word => word
                .parse()
                .or_else(|_| word.parse::<Ipv4Addr>().map(Ipv4Net::from))
                .ok()?,
        };
        let after = |name| {
            words
                .iter()
                .position(|w| *w == name)
                .map(|i| words.get(i + 1))
        };
        Some(Route {
            network: net,
            interface: (*after("dev")??).to_string(),
            metric: after("metric")
                .flatten()
                .and_then(|m| m.parse().ok())
                .unwrap_or(0),
        })
    };
    text.lines().filter_map(line).collect()
}

/// Reads `netstat -rn -f inet` of macOS.
#[must_use]
pub fn parse_netstat(text: &str) -> Vec<Route> {
    let line = |line: &str| {
        let words: Vec<&str> = line.split_whitespace().collect();
        let [target, _, flags, interface, ..] = words[..] else {
            return None;
        };
        // "I" marks a route for bound sockets only: docs/specs/SPEC-0004-macos.md
        let scoped = flags.contains('I') && target == "default";
        Some(Route {
            network: parse_short_network(target)?,
            interface: interface.to_string(),
            metric: scoped.into(),
        })
    };
    text.lines().filter_map(line).collect()
}

// netstat shortens networks: docs/specs/SPEC-0004-macos.md
fn parse_short_network(text: &str) -> Option<Ipv4Net> {
    if text == "default" {
        return Some(Ipv4Net::default());
    }
    let (address, prefix) = match text.split_once('/') {
        Some((address, prefix)) => (address, Some(prefix.parse().ok()?)),
        None => (text, None),
    };
    let mut octets = [0; 4];
    let mut count: u8 = 0;
    for part in address.split('.') {
        *octets.get_mut(usize::from(count))? = part.parse().ok()?;
        count += 1;
    }
    Ipv4Net::new(octets.into(), prefix.unwrap_or(count * 8)).ok()
}

/// The interface that leads to `address`, without the routes through the
/// interface `except`.
#[must_use]
pub fn interface_for<'a>(
    routes: &'a [Route],
    address: Ipv4Addr,
    except: Option<&str>,
) -> Option<&'a str> {
    routes
        .iter()
        .filter(|route| Some(route.interface.as_str()) != except)
        .filter(|route| route.network.contains(&address))
        .min_by_key(|route| (u8::MAX - route.network.prefix_len(), route.metric))
        .map(|route| route.interface.as_str())
}

/// The addresses and routes of this machine. Needs no root.
///
/// # Errors
///
/// Fails when a tool is missing or fails.
pub fn read_network(system: &mut dyn System) -> Result<(Vec<Address>, Vec<Route>), ToolError> {
    match Os::CURRENT {
        Os::Linux => {
            let addresses = system.run("ip", &["-o", "-4", "addr", "show"], "")?;
            let routes = system.run("ip", &["-4", "route", "show"], "")?;
            Ok((
                parse_ip_addr(&addresses.stdout),
                parse_ip_route(&routes.stdout),
            ))
        }
        Os::MacOs => {
            let addresses = system.run("ifconfig", &["-a", "inet"], "")?;
            let routes = system.run("netstat", &["-rn", "-f", "inet"], "")?;
            Ok((
                parse_ifconfig(&addresses.stdout),
                parse_netstat(&routes.stdout),
            ))
        }
    }
}

/// The first pair of tunnel addresses that nothing on this machine uses: the
/// machine's own and the resolver's.
#[must_use]
pub fn free_tunnel_network(addresses: &[Address], routes: &[Route]) -> Option<Ipv4Net> {
    let taken = |candidate: &Ipv4Net| {
        let overlaps = |net: &Ipv4Net| net.contains(candidate) || candidate.contains(net);
        addresses.iter().any(|a| overlaps(&a.network))
            || routes
                .iter()
                .any(|r| r.network.prefix_len() >= 15 && overlaps(&r.network))
    };
    crate::policy::TUNNEL_RANGE
        .subnets(30)
        .ok()?
        .step_by(64)
        .find(|candidate| !taken(candidate))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::samples::networks;

    const IP_ADDR: &str = "\
1: lo    inet 127.0.0.1/8 scope host lo\\       valid_lft forever preferred_lft forever
2: eth0    inet 192.168.5.15/24 metric 200 brd 192.168.5.255 scope global dynamic eth0\\       valid_lft 3107sec
5: tun0    inet 10.8.0.2 peer 10.8.0.1/32 scope global tun0\\       valid_lft forever preferred_lft forever
9: hxtun0    inet 198.18.0.1/30 brd 198.18.0.3 scope global hxtun0\\       valid_lft forever
";

    const IFCONFIG: &str = "\
lo0: flags=8049<UP,LOOPBACK,RUNNING,MULTICAST> mtu 16384
\toptions=1203<RXCSUM,TXCSUM,TXSTATUS,SW_TIMESTAMP>
\tinet 127.0.0.1 netmask 0xff000000
\tinet6 ::1 prefixlen 128 
en0: flags=8863<UP,BROADCAST,SMART,RUNNING,SIMPLEX,MULTICAST> mtu 1500
\tether aa:bb:cc:dd:ee:ff
\tinet6 fe80::1%en0 prefixlen 64 secured scopeid 0xe 
\tinet 192.168.1.62 netmask 0xffffff00 broadcast 192.168.1.255
utun7: flags=8051<UP,POINTOPOINT,RUNNING,MULTICAST> mtu 1500
\tinet 172.16.109.3 --> 172.16.109.3 netmask 0xffffff00
";

    #[test]
    fn addresses_of_linux_are_read() {
        let addresses = parse_ip_addr(IP_ADDR);
        assert_eq!(addresses.len(), 4);
        assert!(addresses[2].point_to_point);
        assert_eq!(
            connected_networks(&addresses),
            networks(&["192.168.5.15/24"])
        );
    }

    #[test]
    fn addresses_of_macos_are_read() {
        let addresses = parse_ifconfig(IFCONFIG);
        assert_eq!(addresses.len(), 3);
        assert_eq!(
            connected_networks(&addresses),
            networks(&["192.168.1.62/24"])
        );
    }

    #[test]
    fn routes_of_linux_are_read() {
        let routes = parse_ip_route(
            "0.0.0.0/1 dev hxtun0 scope link \n\
             default via 192.168.64.1 dev lima0 proto dhcp src 192.168.64.6 metric 100 \n\
             default via 192.168.5.2 dev eth0 proto dhcp src 192.168.5.15 metric 200 \n\
             192.168.5.0/24 dev eth0 proto kernel scope link src 192.168.5.15 metric 200 \n\
             192.168.5.2 dev eth0 proto dhcp scope link metric 200 \n\
             unreachable 10.0.0.0/8\n",
        );
        assert_eq!(routes.len(), 5);
        let to = |address: &str, except| interface_for(&routes, address.parse().unwrap(), except);
        assert_eq!(to("1.2.3.4", None), Some("hxtun0"));
        assert_eq!(to("1.2.3.4", Some("hxtun0")), Some("lima0"));
        assert_eq!(to("192.168.5.9", None), Some("eth0"));
    }

    #[test]
    fn routes_of_macos_are_read() {
        let routes = parse_netstat(
            "Routing tables\n\nInternet:\n\
             Destination        Gateway            Flags               Netif Expire\n\
             default            link#36            UCSIg               utun7       \n\
             default            192.168.1.1        UGScg                 en0       \n\
             0/1                utun9              USc                 utun9       \n\
             128.0/1            utun9              USc                 utun9       \n\
             127                127.0.0.1          UCS                   lo0       \n\
             192.168.1          link#14            UCS                   en0      !\n\
             192.168.1.33       b6:eb:bf:ad:2b:0   UHLWI                 en0    974\n",
        );
        assert_eq!(routes.len(), 7);
        let to = |address: &str, except| interface_for(&routes, address.parse().unwrap(), except);
        assert_eq!(to("200.1.2.3", None), Some("utun9"));
        assert_eq!(to("200.1.2.3", Some("utun9")), Some("en0"));
        assert_eq!(to("127.0.0.1", None), Some("lo0"));
        assert_eq!(to("192.168.1.5", None), Some("en0"));
    }

    #[test]
    fn tunnel_addresses_avoid_what_is_in_use() {
        let free = free_tunnel_network(&[], &parse_ip_route("default via 10.0.0.1 dev eth0\n"));
        assert_eq!(free, Some("198.18.0.0/30".parse().unwrap()));
        let free = free_tunnel_network(&parse_ip_addr(IP_ADDR), &[]);
        assert_eq!(free, Some("198.18.1.0/30".parse().unwrap()));
        let all = parse_ip_route("198.18.0.0/15 dev eth0\n");
        assert_eq!(free_tunnel_network(&[], &all), None);
    }

    #[test]
    fn this_machine_can_be_looked_at() {
        if let Ok((addresses, _)) = read_network(&mut crate::system::RealSystem) {
            assert!(addresses.iter().any(|a| a.network.addr().is_loopback()));
        }
    }
}
