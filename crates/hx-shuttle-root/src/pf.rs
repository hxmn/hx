//! The lock as rules for pf, the packet filter of macOS.

use std::fmt::Display;

use crate::policy::Openings;

/// The anchor that holds the rules of the lock.
// The stock rules evaluate com.apple/* in alphabetical order: docs/specs/SPEC-0004-macos.md
pub const ANCHOR: &str = "com.apple/000.hx-shuttle";

/// How `pfctl -s rules` shows the rule that reaches the anchor.
pub const PARENT_ANCHOR: &str = "anchor \"com.apple/*\"";

/// The rules of the anchor, for `pfctl -a ANCHOR -f -`.
#[must_use]
pub fn rules(openings: &Openings, tun: &str) -> String {
    let server = openings.server.ip();
    let port = openings.server.port();
    // pf refuses an empty list of ports: docs/specs/SPEC-0004-macos.md
    let fast_path = |rule: &dyn Fn(u16) -> String| openings.fast_path.map_or(String::new(), rule);
    let fast_out = fast_path(&|port| {
        format!("pass out quick inet proto udp from any to <hx_server> port {port} no state\n")
    });
    let fast_in = fast_path(&|port| {
        format!("pass in quick inet proto udp from <hx_server> port {port} to any no state\n")
    });
    // A state would let its connection skip changed rules: docs/specs/SPEC-0004-macos.md
    let outgoing = format!(
        "\
pass quick on lo0 all no state
pass quick on {tun} all no state
block drop out quick proto {{ tcp udp }} from any to any port 53
pass out quick inet proto udp from any port 68 to <hx_dhcp> port 67 no state
block drop out quick inet from any to {{ 224.0.0.0/4 255.255.255.255 }}
block drop out quick inet from any to <hx_bcast>
pass out quick inet proto tcp from any to <hx_server> port {port} no state
{fast_out}pass out quick inet from any to <hx_local> no state
block drop out quick all
"
    );
    // Another anchor's states could let answers out: docs/adrs/ADR-0009-shuttle-tunnel-and-lock.md
    let incoming = format!(
        "\
pass in quick inet proto udp from any port 67 to any port 68 no state
pass in quick inet proto tcp from <hx_server> port {port} to any no state
{fast_in}\
pass in quick inet proto icmp all icmp-type unreach code needfrag no state
block drop in quick inet from ! <hx_local> to any
block drop in quick inet6 all
"
    );
    [
        table("hx_server", &[server]),
        table("hx_local", &openings.local),
        table("hx_bcast", &openings.broadcast),
        table("hx_dhcp", &openings.dhcp),
        outgoing,
        incoming,
    ]
    .concat()
}

// pf refuses an empty list: docs/specs/SPEC-0004-macos.md
fn table(name: &str, entries: &[impl Display]) -> String {
    if entries.is_empty() {
        return format!("table <{name}> persist\n");
    }
    let entries: Vec<String> = entries.iter().map(ToString::to_string).collect();
    format!("table <{name}> persist {{ {} }}\n", entries.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::samples::{networks, policy};

    #[test]
    fn without_openings_only_the_server_is_reachable() {
        let openings = Openings::new(&policy(false, &[]), &networks(&["192.168.1.62/24"]));
        let expected = "\
table <hx_server> persist { 203.0.113.1 }
table <hx_local> persist
table <hx_bcast> persist
table <hx_dhcp> persist { 255.255.255.255/32 192.168.1.0/24 }
pass quick on lo0 all no state
pass quick on utun9 all no state
block drop out quick proto { tcp udp } from any to any port 53
pass out quick inet proto udp from any port 68 to <hx_dhcp> port 67 no state
block drop out quick inet from any to { 224.0.0.0/4 255.255.255.255 }
block drop out quick inet from any to <hx_bcast>
pass out quick inet proto tcp from any to <hx_server> port 22 no state
pass out quick inet from any to <hx_local> no state
block drop out quick all
pass in quick inet proto udp from any port 67 to any port 68 no state
pass in quick inet proto tcp from <hx_server> port 22 to any no state
pass in quick inet proto icmp all icmp-type unreach code needfrag no state
block drop in quick inet from ! <hx_local> to any
block drop in quick inet6 all
";
        assert_eq!(rules(&openings, "utun9"), expected);
    }

    #[test]
    fn the_fast_path_opens_one_port_of_the_server() {
        let mut openings = Openings::new(&policy(false, &[]), &networks(&["192.168.1.62/24"]));
        openings.fast_path = Some(60001);
        let text = rules(&openings, "utun9");
        let out = "pass out quick inet proto udp from any to <hx_server> port 60001 no state\n";
        let back = "pass in quick inet proto udp from <hx_server> port 60001 to any no state\n";
        assert!(text.find(out).unwrap() < text.find("block drop out quick all").unwrap());
        assert!(text.find(back).unwrap() < text.find("block drop in quick").unwrap());
    }

    #[test]
    fn dns_is_blocked_before_local_networks_are_allowed() {
        let openings = Openings::new(&policy(true, &[]), &networks(&["192.168.1.62/24"]));
        let text = rules(&openings, "utun9");
        assert!(text.contains("table <hx_local> persist { 192.168.1.0/24 }\n"));
        assert!(text.contains("table <hx_bcast> persist { 192.168.1.0 192.168.1.255 }\n"));
        let dns = text.find("port 53").unwrap();
        let broadcast = text.find("to <hx_bcast>").unwrap();
        let local = text.find("to <hx_local>").unwrap();
        assert!(dns < local && broadcast < local);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn pfctl_accepts_the_rules() {
        use std::io::Write;
        for lan in [false, true] {
            let mut openings = Openings::new(&policy(lan, &[]), &networks(&["192.168.1.62/24"]));
            openings.fast_path = lan.then_some(60001);
            let mut file = tempfile::NamedTempFile::new().unwrap();
            file.write_all(rules(&openings, "utun9").as_bytes())
                .unwrap();
            let output = std::process::Command::new("/sbin/pfctl")
                .arg("-nf")
                .arg(file.path())
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
        }
    }
}
