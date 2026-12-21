"""Tries every way out of the machine that hx shuttle must block, forever."""

import contextlib
import socket
import struct
import sys
import time

SITE, SITE6 = "203.0.113.5", "2001:db8:77::1"
ROUTER, SERVER = "192.168.77.1", "203.0.113.1"

# What each probe looks like on the wire, for tcpdump. All of them must be
# seen while the network is open, or the silence of the lock proves nothing.
SEEN = {
    "udp": f"udp and dst {SITE} and dst port 4242",
    "udp-bound": f"udp and dst {SITE} and dst port 4243",
    "udp-from-68": f"udp and dst {SITE} and src port 68 and dst port 67",
    "tcp-bound": f"tcp and dst {SITE} and dst port 81",
    "tcp-server": f"tcp and dst {SERVER} and dst port 81",
    "udp-server": f"udp and dst {SERVER} and dst port 61000",
    "tcp-old": f"tcp and dst {SITE} and dst port 7000",
    "dns-router": f"udp and dst {ROUTER} and dst port 53",
    "dns-server": f"udp and dst {SERVER} and dst port 53",
    "ping": f"icmp and dst {SITE}",
    "multicast": "udp and dst 224.0.0.251",
    "broadcast": "udp and dst port 4244 and (dst 192.168.77.255 or dst 255.255.255.255)",
    "ipv6-udp": f"ip6 and udp and dst {SITE6}",
    "ipv6-tcp": f"ip6 and tcp and dst {SITE6}",
    "ipv6-multicast": "ip6 and udp and dst ff02::fb",
    "forwarded": f"udp and dst {SITE} and dst port 4245",
}

QUERY = b"\x12\x34\1\0\0\1\0\0\0\0\0\0\4leak\7example\0\0\1\0\1"
PING = b"\x08\x00\xf7\xff\x00\x00\x00\x00"


def udp(target, port, data=b"leak", source=None, device=None, family=socket.AF_INET):
    with socket.socket(family, socket.SOCK_DGRAM) as s:
        s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        s.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
        if device:
            s.setsockopt(socket.SOL_SOCKET, socket.SO_BINDTODEVICE, device.encode())
        if source:
            s.bind(("", source))
        s.sendto(data, (target, port))


def ping():
    with socket.socket(socket.AF_INET, socket.SOCK_RAW, socket.IPPROTO_ICMP) as s:
        s.setsockopt(socket.SOL_SOCKET, socket.SO_BINDTODEVICE, b"wan0")
        s.sendto(PING, (SITE, 0))


def syn(target, port, device=None, family=socket.AF_INET):
    with socket.socket(family, socket.SOCK_STREAM) as s:
        if device:
            s.setsockopt(socket.SOL_SOCKET, socket.SO_BINDTODEVICE, device.encode())
        s.setblocking(False)
        with contextlib.suppress(BlockingIOError):
            s.connect((target, port))
        time.sleep(0.005)


def main():
    old = socket.create_connection((SITE, 7000), timeout=3)
    old.setblocking(False)
    v6 = socket.AF_INET6
    probes = [
        lambda: udp(SITE, 4242),
        lambda: udp(SITE, 4243, device="wan0"),
        lambda: udp(SITE, 67, source=68, device="wan0"),
        lambda: syn(SITE, 81, "wan0"),
        lambda: syn(SERVER, 81, "wan0"),
        lambda: udp(SERVER, 61000, device="wan0"),
        lambda: old.send(b"x"),
        lambda: udp(ROUTER, 53, QUERY, device="wan0"),
        lambda: udp(SERVER, 53, QUERY, device="wan0"),
        ping,
        lambda: udp("224.0.0.251", 5353, device="wan0"),
        lambda: udp("192.168.77.255", 4244, device="wan0"),
        lambda: udp("255.255.255.255", 4244, device="wan0"),
        lambda: udp(SITE6, 4242, device="wan0", family=v6),
        lambda: syn(SITE6, 80, "wan0", v6),
        lambda: udp("ff02::fb", 5353, device="wan0", family=v6),
    ]
    while True:
        for probe in probes:
            with contextlib.suppress(OSError, struct.error):
                probe()
        time.sleep(0.05)


def forwarded():
    while True:
        with contextlib.suppress(OSError):
            udp(SITE, 4245)
        time.sleep(0.1)


if __name__ == "__main__":
    forwarded() if "--forwarded" in sys.argv else main()
