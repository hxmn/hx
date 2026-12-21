//! Packets hx answers with itself. They go back into the TUN device and
//! never leave this machine.

use std::net::SocketAddrV4;

use smoltcp::phy::ChecksumCapabilities;
use smoltcp::wire::{
    Icmpv4DstUnreachable, Icmpv4Packet, Icmpv4Repr, Icmpv6DstUnreachable, Icmpv6Packet, Icmpv6Repr,
    IpAddress, IpProtocol, IpVersion, Ipv4Packet, Ipv4Repr, Ipv6Packet, Ipv6Repr, TcpControl,
    TcpPacket, TcpRepr, TcpSeqNumber, UdpPacket, UdpRepr,
};

const HOP_LIMIT: u8 = 64;

/// How much of the packet an ICMP error quotes: enough for the ports.
const QUOTED: usize = 64;

/// The RST that refuses `packet`, a TCP segment over IPv4 or IPv6. `None`
/// for a RST, which must not be answered, and for anything broken.
pub fn tcp_reset(packet: &[u8]) -> Option<Vec<u8>> {
    let (source, target, body): (IpAddress, IpAddress, &[u8]) = match IpVersion::of_packet(packet) {
        Ok(IpVersion::Ipv4) => {
            let ip = Ipv4Packet::new_checked(packet).ok()?;
            (ip.src_addr().into(), ip.dst_addr().into(), ip.payload())
        }
        Ok(IpVersion::Ipv6) => {
            let ip = Ipv6Packet::new_checked(packet).ok()?;
            (ip.src_addr().into(), ip.dst_addr().into(), ip.payload())
        }
        Err(_) => return None,
    };
    let tcp = TcpPacket::new_checked(body).ok()?;
    if tcp.rst() {
        return None;
    }
    // RFC 9293, 3.10.7.1: a segment with an ACK gets its number back; any
    // other one is acknowledged.
    let (seq_number, ack_number) = if tcp.ack() {
        (tcp.ack_number(), None)
    } else {
        (TcpSeqNumber(0), Some(tcp.seq_number() + tcp.segment_len()))
    };
    let repr = TcpRepr {
        src_port: tcp.dst_port(),
        dst_port: tcp.src_port(),
        control: TcpControl::Rst,
        seq_number,
        ack_number,
        window_len: 0,
        window_scale: None,
        max_seg_size: None,
        sack_permitted: false,
        sack_ranges: [None; 3],
        timestamp: None,
        payload: &[],
    };
    let mut segment = vec![0; repr.buffer_len()];
    repr.emit(
        &mut TcpPacket::new_unchecked(&mut segment),
        &target,
        &source,
        &ChecksumCapabilities::default(),
    );
    Some(ip_packet(target, source, IpProtocol::Tcp, &segment))
}

/// "Port unreachable" for a UDP packet over IPv4.
pub fn port_unreachable(packet: &[u8]) -> Option<Vec<u8>> {
    icmpv4_error(packet, Icmpv4DstUnreachable::PortUnreachable)
}

/// "Host unreachable" for a packet over IPv4.
pub fn host_unreachable(packet: &[u8]) -> Option<Vec<u8>> {
    icmpv4_error(packet, Icmpv4DstUnreachable::HostUnreachable)
}

fn icmpv4_error(packet: &[u8], reason: Icmpv4DstUnreachable) -> Option<Vec<u8>> {
    let ip = Ipv4Packet::new_checked(packet).ok()?;
    let body = ip.payload();
    let repr = Icmpv4Repr::DstUnreachable {
        reason,
        header: Ipv4Repr {
            src_addr: ip.src_addr(),
            dst_addr: ip.dst_addr(),
            next_header: ip.next_header(),
            payload_len: body.len(),
            hop_limit: ip.hop_limit(),
        },
        data: &body[..body.len().min(QUOTED)],
    };
    let mut message = vec![0; repr.buffer_len()];
    repr.emit(
        &mut Icmpv4Packet::new_unchecked(&mut message[..]),
        &ChecksumCapabilities::default(),
    );
    Some(ip_packet(
        ip.dst_addr().into(),
        ip.src_addr().into(),
        IpProtocol::Icmp,
        &message,
    ))
}

/// "No route" for a packet over IPv6.
pub fn v6_unreachable(packet: &[u8]) -> Option<Vec<u8>> {
    let ip = Ipv6Packet::new_checked(packet).ok()?;
    let body = ip.payload();
    let repr = Icmpv6Repr::DstUnreachable {
        reason: Icmpv6DstUnreachable::NoRoute,
        header: Ipv6Repr {
            src_addr: ip.src_addr(),
            dst_addr: ip.dst_addr(),
            next_header: ip.next_header(),
            payload_len: body.len(),
            hop_limit: ip.hop_limit(),
        },
        data: &body[..body.len().min(QUOTED)],
    };
    let mut message = vec![0; repr.buffer_len()];
    repr.emit(
        &ip.dst_addr(),
        &ip.src_addr(),
        &mut Icmpv6Packet::new_unchecked(&mut message[..]),
        &ChecksumCapabilities::default(),
    );
    Some(ip_packet(
        ip.dst_addr().into(),
        ip.src_addr().into(),
        IpProtocol::Icmpv6,
        &message,
    ))
}

/// A UDP packet over IPv4, for DNS answers.
pub fn udp(from: SocketAddrV4, to: SocketAddrV4, payload: &[u8]) -> Vec<u8> {
    let repr = UdpRepr {
        src_port: from.port(),
        dst_port: to.port(),
    };
    let (source, target) = ((*from.ip()).into(), (*to.ip()).into());
    let mut body = vec![0; repr.header_len() + payload.len()];
    repr.emit(
        &mut UdpPacket::new_unchecked(&mut body[..]),
        &source,
        &target,
        payload.len(),
        |buffer| buffer.copy_from_slice(payload),
        &ChecksumCapabilities::default(),
    );
    ip_packet(source, target, IpProtocol::Udp, &body)
}

fn ip_packet(source: IpAddress, target: IpAddress, protocol: IpProtocol, body: &[u8]) -> Vec<u8> {
    let mut packet;
    let header_len;
    match (source, target) {
        (IpAddress::Ipv4(src_addr), IpAddress::Ipv4(dst_addr)) => {
            let repr = Ipv4Repr {
                src_addr,
                dst_addr,
                next_header: protocol,
                payload_len: body.len(),
                hop_limit: HOP_LIMIT,
            };
            header_len = repr.buffer_len();
            packet = vec![0; header_len + body.len()];
            repr.emit(
                &mut Ipv4Packet::new_unchecked(&mut packet[..]),
                &ChecksumCapabilities::default(),
            );
        }
        (IpAddress::Ipv6(src_addr), IpAddress::Ipv6(dst_addr)) => {
            let repr = Ipv6Repr {
                src_addr,
                dst_addr,
                next_header: protocol,
                payload_len: body.len(),
                hop_limit: HOP_LIMIT,
            };
            header_len = repr.buffer_len();
            packet = vec![0; header_len + body.len()];
            repr.emit(&mut Ipv6Packet::new_unchecked(&mut packet[..]));
        }
        _ => unreachable!("both addresses come from one packet"),
    }
    packet[header_len..].copy_from_slice(body);
    packet
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::packet::samples::{PROGRAM, addr, ipv6, tcp, udp as udp_sample};

    #[test]
    fn a_syn_is_refused_with_its_number_acknowledged() {
        let target = addr("192.0.2.7:443");
        let syn = tcp(addr(PROGRAM), target, TcpControl::Syn, 100, None, b"");
        let reset = tcp_reset(&syn).unwrap();
        let ip = Ipv4Packet::new_checked(&reset[..]).unwrap();
        assert!(ip.verify_checksum());
        assert_eq!(ip.src_addr(), *target.ip());
        assert_eq!(ip.dst_addr(), *addr(PROGRAM).ip());
        let segment = TcpPacket::new_checked(ip.payload()).unwrap();
        assert!(segment.verify_checksum(&ip.src_addr().into(), &ip.dst_addr().into()));
        assert!(segment.rst() && segment.ack());
        assert_eq!(segment.ack_number(), TcpSeqNumber(101));
        assert_eq!((segment.src_port(), segment.dst_port()), (443, 40000));
    }

    #[test]
    fn an_unknown_connection_is_reset_with_its_own_number() {
        let target = addr("192.0.2.7:443");
        let data = tcp(addr(PROGRAM), target, TcpControl::None, 5, Some(77), b"abc");
        let reset = tcp_reset(&data).unwrap();
        let ip = Ipv4Packet::new_checked(&reset[..]).unwrap();
        let segment = TcpPacket::new_checked(ip.payload()).unwrap();
        assert!(segment.rst() && !segment.ack());
        assert_eq!(segment.seq_number(), TcpSeqNumber(77));
        assert_eq!(tcp_reset(&reset), None, "a RST is not answered");
    }

    #[test]
    fn rejected_udp_names_the_port() {
        let packet = udp_sample(addr(PROGRAM), addr("192.0.2.7:443"), &[7; 1200]);
        let answer = port_unreachable(&packet).unwrap();
        let ip = Ipv4Packet::new_checked(&answer[..]).unwrap();
        assert_eq!(ip.next_header(), IpProtocol::Icmp);
        assert_eq!(ip.dst_addr(), *addr(PROGRAM).ip());
        let icmp = Icmpv4Packet::new_checked(ip.payload()).unwrap();
        assert!(icmp.verify_checksum());
        assert_eq!((u8::from(icmp.msg_type()), icmp.msg_code()), (3, 3));
        // Behind the 8 bytes of ICMP: the quoted IP header, then the ports.
        assert_eq!(&ip.payload()[8 + 20..8 + 24], &[0x9c, 0x40, 1, 187]);
    }

    #[test]
    fn ipv6_gets_an_answer_too() {
        let site = "2001:db8::7".parse().unwrap();
        let answer = v6_unreachable(&ipv6(site, IpProtocol::Udp, &[0; 8])).unwrap();
        let ip = Ipv6Packet::new_checked(&answer[..]).unwrap();
        assert_eq!(ip.next_header(), IpProtocol::Icmpv6);
        let icmp = Icmpv6Packet::new_checked(ip.payload()).unwrap();
        assert!(icmp.verify_checksum(&ip.src_addr(), &ip.dst_addr()));
    }
}
