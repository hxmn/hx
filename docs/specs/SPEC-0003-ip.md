# IP, TCP, ICMP and DNS

- RFC 9293, 3.10.7.1: a reset that answers a segment with an ACK takes its
  sequence number from it. Any other segment is acknowledged. A reset is never
  answered.
- RFC 1122, 3.2.2, and RFC 4443, 2.4: an ICMP error never answers an ICMP
  error, and quotes the header of the packet and at least 8 bytes behind it.
  The ports are in there.
- Only the first fragment of a packet has ports. The kernel does not fragment
  TCP on a device whose MTU it knows, and a DNS query is far smaller than the
  9000 bytes of the TUN device.
- RFC 1035, 4.1.1: an answer has the id of its query in the first two bytes.
  RFC 1035, 2.3.4 and RFC 2181, 11: a name may hold any byte.
- `198.18.0.0/15` is set aside for benchmarks (RFC 2544). hx takes the
  addresses of the tunnel from it.
