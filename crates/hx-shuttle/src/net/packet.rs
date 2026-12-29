//! What a packet from the TUN device is, and what is to be done with it.

use std::net::SocketAddrV4;

use smoltcp::wire::{IpProtocol, IpVersion, Ipv4Packet, Ipv6Packet, TcpPacket, UdpPacket};

const DNS_PORT: u16 = 53;

/// A TCP connection as the packets of the program show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FlowKey {
    /// The end on this machine.
    pub program: SocketAddrV4,
    /// The end it talks to.
    pub target: SocketAddrV4,
}

/// What the stack does with a packet.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict<'a> {
    /// A segment of a TCP connection. `opens` is set on the first one.
    Tcp {
        /// Which connection it belongs to.
        key: FlowKey,
        /// Whether it opens one.
        opens: bool,
    },
    /// Answer with a RST.
    ResetTcp,
    /// A DNS query, to whatever address.
    Dns {
        /// Who asks.
        program: SocketAddrV4,
        /// Who is asked.
        resolver: SocketAddrV4,
        /// The question, as DNS writes it.
        query: &'a [u8],
    },
    /// Count it and answer that the port is unreachable.
    RejectUdp,
    /// Count it as ICMP and discard it.
    DropIcmp,
    /// Answer that the destination is unreachable: IPv6 is not tunnelled.
    RejectV6,
    /// Discard it.
    Drop,
}

/// Decides about one IP packet. `server` is the endpoint of the SSH
/// connection, which must never be carried by itself.
#[must_use]
pub fn classify(packet: &[u8], server: SocketAddrV4) -> Verdict<'_> {
    if packet.is_empty() {
        return Verdict::Drop;
    }
    match IpVersion::of_packet(packet) {
        Ok(IpVersion::Ipv4) => classify_v4(packet, server),
        Ok(IpVersion::Ipv6) => classify_v6(packet),
        Err(_) => Verdict::Drop,
    }
}

fn classify_v4(packet: &[u8], server: SocketAddrV4) -> Verdict<'_> {
    let Ok(ip) = Ipv4Packet::new_checked(packet) else {
        return Verdict::Drop;
    };
    let (source, target) = (ip.src_addr(), ip.dst_addr());
    if target.is_multicast() || target.is_broadcast() || target.is_unspecified() {
        return Verdict::Drop;
    }
    // Later fragments have no ports: docs/specs/SPEC-0003-ip.md
    if ip.frag_offset() != 0 || ip.more_frags() {
        return Verdict::Drop;
    }
    match ip.next_header() {
        IpProtocol::Tcp => {
            let Ok(tcp) = TcpPacket::new_checked(ip.payload()) else {
                return Verdict::Drop;
            };
            let key = FlowKey {
                program: SocketAddrV4::new(source, tcp.src_port()),
                target: SocketAddrV4::new(target, tcp.dst_port()),
            };
            if key.target == server {
                return Verdict::ResetTcp;
            }
            Verdict::Tcp {
                key,
                opens: tcp.syn() && !tcp.ack() && !tcp.rst(),
            }
        }
        IpProtocol::Udp => {
            let Ok(udp) = UdpPacket::new_checked(ip.payload()) else {
                return Verdict::Drop;
            };
            if udp.dst_port() != DNS_PORT {
                return Verdict::RejectUdp;
            }
            Verdict::Dns {
                program: SocketAddrV4::new(source, udp.src_port()),
                resolver: SocketAddrV4::new(target, DNS_PORT),
                query: udp.payload(),
            }
        }
        IpProtocol::Icmp => Verdict::DropIcmp,
        _ => Verdict::Drop,
    }
}

fn classify_v6(packet: &[u8]) -> Verdict<'_> {
    let Ok(ip) = Ipv6Packet::new_checked(packet) else {
        return Verdict::Drop;
    };
    if ip.dst_addr().is_multicast() {
        return Verdict::Drop;
    }
    match ip.next_header() {
        IpProtocol::Tcp => Verdict::ResetTcp,
        // No error may answer an ICMP error: docs/specs/SPEC-0003-ip.md
        IpProtocol::Icmpv6 => Verdict::DropIcmp,
        _ => Verdict::RejectV6,
    }
}

#[cfg(test)]
pub(crate) mod samples {
    //! Packets for the tests of this module and its neighbours.

    use std::net::{Ipv6Addr, SocketAddrV4};

    use smoltcp::phy::ChecksumCapabilities;
    use smoltcp::wire::{
        IpProtocol, Ipv4Packet, Ipv4Repr, Ipv6Packet, Ipv6Repr, TcpControl, TcpPacket, TcpRepr,
        TcpSeqNumber, UdpPacket, UdpRepr,
    };

    pub const SERVER: &str = "203.0.113.1:22";
    pub const PROGRAM: &str = "198.18.0.1:40000";

    pub fn address(text: &str) -> SocketAddrV4 {
        text.parse().unwrap()
    }

    pub fn ipv4(
        from: SocketAddrV4,
        to: SocketAddrV4,
        protocol: IpProtocol,
        body: &[u8],
    ) -> Vec<u8> {
        let repr = Ipv4Repr {
            src_addr: *from.ip(),
            dst_addr: *to.ip(),
            next_header: protocol,
            payload_len: body.len(),
            hop_limit: 64,
        };
        let mut packet = vec![0; repr.buffer_len() + body.len()];
        repr.emit(
            &mut Ipv4Packet::new_unchecked(&mut packet),
            &ChecksumCapabilities::default(),
        );
        packet[repr.buffer_len()..].copy_from_slice(body);
        packet
    }

    pub fn tcp(
        from: SocketAddrV4,
        to: SocketAddrV4,
        control: TcpControl,
        sequence: i32,
        acknowledged: Option<i32>,
        payload: &[u8],
    ) -> Vec<u8> {
        let repr = TcpRepr {
            src_port: from.port(),
            dst_port: to.port(),
            control,
            seq_number: TcpSeqNumber(sequence),
            ack_number: acknowledged.map(TcpSeqNumber),
            window_len: 60_000,
            window_scale: None,
            max_seg_size: (control == TcpControl::Syn).then_some(1400),
            sack_permitted: false,
            sack_ranges: [None; 3],
            timestamp: None,
            payload,
        };
        let mut body = vec![0; repr.buffer_len()];
        repr.emit(
            &mut TcpPacket::new_unchecked(&mut body),
            &(*from.ip()).into(),
            &(*to.ip()).into(),
            &ChecksumCapabilities::default(),
        );
        ipv4(from, to, IpProtocol::Tcp, &body)
    }

    pub fn udp(from: SocketAddrV4, to: SocketAddrV4, payload: &[u8]) -> Vec<u8> {
        let repr = UdpRepr {
            src_port: from.port(),
            dst_port: to.port(),
        };
        let mut body = vec![0; repr.header_len() + payload.len()];
        repr.emit(
            &mut UdpPacket::new_unchecked(&mut body),
            &(*from.ip()).into(),
            &(*to.ip()).into(),
            payload.len(),
            |buffer| buffer.copy_from_slice(payload),
            &ChecksumCapabilities::default(),
        );
        ipv4(from, to, IpProtocol::Udp, &body)
    }

    pub fn ipv6(to: Ipv6Addr, protocol: IpProtocol, body: &[u8]) -> Vec<u8> {
        let repr = Ipv6Repr {
            src_addr: "2001:db8::1".parse().unwrap(),
            dst_addr: to,
            next_header: protocol,
            payload_len: body.len(),
            hop_limit: 64,
        };
        let mut packet = vec![0; repr.buffer_len() + body.len()];
        repr.emit(&mut Ipv6Packet::new_unchecked(&mut packet));
        packet[repr.buffer_len()..].copy_from_slice(body);
        packet
    }
}

#[cfg(test)]
mod tests {
    use super::samples::{PROGRAM, SERVER, address, ipv4, ipv6, tcp, udp};
    use super::*;
    use smoltcp::wire::TcpControl;

    fn verdict(packet: &[u8]) -> Verdict<'_> {
        classify(packet, address(SERVER))
    }

    #[test]
    fn tcp_segments_belong_to_a_connection() {
        let (program, target) = (address(PROGRAM), address("192.0.2.7:443"));
        let key = FlowKey { program, target };
        let syn = tcp(program, target, TcpControl::Syn, 1, None, b"");
        assert_eq!(verdict(&syn), Verdict::Tcp { key, opens: true });
        let data = tcp(program, target, TcpControl::Psh, 2, Some(1), b"x");
        assert_eq!(verdict(&data), Verdict::Tcp { key, opens: false });
        let syn_ack = tcp(program, target, TcpControl::Syn, 1, Some(1), b"");
        assert_eq!(verdict(&syn_ack), Verdict::Tcp { key, opens: false });
    }

    #[test]
    fn the_tunnel_never_carries_itself() {
        let syn = tcp(
            address(PROGRAM),
            address(SERVER),
            TcpControl::Syn,
            1,
            None,
            b"",
        );
        assert_eq!(verdict(&syn), Verdict::ResetTcp);
        let other_port = tcp(
            address(PROGRAM),
            address("203.0.113.1:443"),
            TcpControl::Syn,
            1,
            None,
            b"",
        );
        assert!(matches!(
            verdict(&other_port),
            Verdict::Tcp { opens: true, .. }
        ));
    }

    #[test]
    fn dns_goes_to_the_server_whatever_its_address() {
        for resolver in ["198.18.0.2:53", "8.8.8.8:53", "192.168.1.1:53"] {
            let packet = udp(address(PROGRAM), address(resolver), b"query");
            let expected = Verdict::Dns {
                program: address(PROGRAM),
                resolver: address(resolver),
                query: b"query",
            };
            assert_eq!(verdict(&packet), expected);
        }
    }

    #[test]
    fn everything_else_is_rejected_or_dropped() {
        let program = address(PROGRAM);
        let quic = udp(program, address("192.0.2.7:443"), b"x");
        assert_eq!(verdict(&quic), Verdict::RejectUdp);
        for group in ["224.0.0.251:5353", "255.255.255.255:67", "0.0.0.0:9"] {
            assert_eq!(verdict(&udp(program, address(group), b"x")), Verdict::Drop);
        }
        let ping = ipv4(
            program,
            address("192.0.2.7:0"),
            IpProtocol::Icmp,
            &[8, 0, 0, 0, 0, 0, 0, 0],
        );
        assert_eq!(verdict(&ping), Verdict::DropIcmp);
        let gre = ipv4(
            program,
            address("192.0.2.7:0"),
            IpProtocol::Unknown(47),
            &[0; 8],
        );
        assert_eq!(verdict(&gre), Verdict::Drop);
        let mut fragment = udp(program, address("192.0.2.7:53"), b"x");
        fragment[6] = 0x20;
        assert_eq!(verdict(&fragment), Verdict::Drop);
        for broken in [&[][..], &[0x45], &[0x60, 0, 0], &[0xff; 40]] {
            assert_eq!(verdict(broken), Verdict::Drop);
        }
    }

    #[test]
    fn ipv6_is_refused() {
        let site = "2001:db8::7".parse().unwrap();
        assert_eq!(
            verdict(&ipv6(site, IpProtocol::Tcp, &[0; 20])),
            Verdict::ResetTcp
        );
        assert_eq!(
            verdict(&ipv6(site, IpProtocol::Udp, &[0; 8])),
            Verdict::RejectV6
        );
        assert_eq!(
            verdict(&ipv6(site, IpProtocol::Icmpv6, &[128, 0, 0, 0])),
            Verdict::DropIcmp
        );
        let mdns = "ff02::fb".parse().unwrap();
        assert_eq!(
            verdict(&ipv6(mdns, IpProtocol::Udp, &[0; 8])),
            Verdict::Drop
        );
    }
}
