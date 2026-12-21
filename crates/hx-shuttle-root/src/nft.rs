//! The lock as rules for nftables, the packet filter of Linux.

use std::fmt::Display;
use std::net::Ipv4Addr;

use crate::policy::Openings;

pub const TABLE: &str = "hx_shuttle";

/// Replaces the table in one transaction, for `nft -f -`. There is no moment
/// without rules.
///
/// The verdicts fall in `postrouting`, which every packet passes on its way
/// out, sent or forwarded. Only there is the interface final: the `dns`
/// chain changes the target of a query after its route was chosen.
pub fn rules(openings: &Openings, tun: &str, resolver: Ipv4Addr) -> String {
    let server = format!("{} . {}", openings.server.ip(), openings.server.port());
    let sets = [
        set("server", "ipv4_addr . inet_service", false, &[server]),
        set("local", "ipv4_addr", true, &openings.local),
        set("dhcp", "ipv4_addr", true, &openings.dhcp),
        set("bcast", "ipv4_addr", false, &openings.broadcast),
    ]
    .join("\n");
    format!(
        "\
table inet {TABLE}
delete table inet {TABLE}
table inet {TABLE} {{
{sets}
  chain lock {{
    type filter hook postrouting priority 0; policy drop;
    oifname {{ \"lo\", \"{tun}\" }} accept
    meta l4proto {{ tcp, udp }} th dport 53 drop
    udp sport 68 udp dport 67 ip daddr @dhcp accept
    ip daddr {{ 224.0.0.0/4, 255.255.255.255 }} drop
    ip daddr @bcast drop
    ip daddr . tcp dport @server accept
    ip daddr @local accept
    drop
  }}
  chain dns {{
    type nat hook output priority -100;
    oifname != \"lo\" meta l4proto {{ tcp, udp }} th dport 53 dnat ip to {resolver}
  }}
}}
"
    )
}

/// nft refuses an empty list of elements, so an empty set is only declared.
fn set(name: &str, kind: &str, ranges: bool, entries: &[impl Display]) -> String {
    let flags = if ranges { " flags interval;" } else { "" };
    let elements = if entries.is_empty() {
        String::new()
    } else {
        let entries: Vec<String> = entries.iter().map(ToString::to_string).collect();
        format!(" elements = {{ {} }}", entries.join(", "))
    };
    format!("  set {name} {{ type {kind};{flags}{elements} }}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::samples::{nets, policy};

    fn text(lan: bool) -> String {
        let openings = Openings::new(&policy(lan, &[]), &nets(&["192.168.1.62/24"]));
        rules(&openings, "hxtun0", "198.18.0.2".parse().unwrap())
    }

    #[test]
    fn locked_down() {
        let expected = "\
table inet hx_shuttle
delete table inet hx_shuttle
table inet hx_shuttle {
  set server { type ipv4_addr . inet_service; elements = { 203.0.113.1 . 22 } }
  set local { type ipv4_addr; flags interval; }
  set dhcp { type ipv4_addr; flags interval; elements = { 255.255.255.255/32, 192.168.1.0/24 } }
  set bcast { type ipv4_addr; }
  chain lock {
    type filter hook postrouting priority 0; policy drop;
    oifname { \"lo\", \"hxtun0\" } accept
    meta l4proto { tcp, udp } th dport 53 drop
    udp sport 68 udp dport 67 ip daddr @dhcp accept
    ip daddr { 224.0.0.0/4, 255.255.255.255 } drop
    ip daddr @bcast drop
    ip daddr . tcp dport @server accept
    ip daddr @local accept
    drop
  }
  chain dns {
    type nat hook output priority -100;
    oifname != \"lo\" meta l4proto { tcp, udp } th dport 53 dnat ip to 198.18.0.2
  }
}
";
        assert_eq!(text(false), expected);
    }

    #[test]
    fn dns_is_blocked_before_local_networks_are_allowed() {
        let text = text(true);
        assert!(text.contains("elements = { 192.168.1.0, 192.168.1.255 }"));
        let dns = text.find("th dport 53 drop").unwrap();
        let broadcast = text.find("@bcast drop").unwrap();
        let local = text.find("@local accept").unwrap();
        assert!(dns < local && broadcast < local);
    }
}
