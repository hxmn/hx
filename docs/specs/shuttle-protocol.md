# hx and its server helper

Client and server always run the same version (ADR-0010), so the protocol has
no version of its own. Numbers are in network byte order.
`crates/hx-shuttle/src/protocol.rs` implements it.

## Starting the helper

ssh runs a `sh` script. Each line it means for hx starts with `hx-shuttle: `;
anything else before the marker is noise, up to 64 KiB.

| Direction | Line | Meaning |
|-----------|------|---------|
| to hx | `system <uname -s> <uname -m>` | Always the first |
| to the script | `<key> <size>` | Version and hash of the binary, and its length |
| to hx | `have` or `need` | Whether the binary is there. After `need`, hx sends it |
| to hx | `run` | The helper starts now |
| to hx | `failed <reason>` | The script gives up |

hx sends nothing between the binary and `run`: the tool that stores the upload
may read ahead.

## Streams

yamux runs over the helper's stdin and stdout. The client opens every stream,
and starts it with 7 bytes: a kind, an IPv4 address and a port.

| Kind | Stream | Address |
|------|--------|---------|
| 0 | Control: pings. The first stream | zero |
| 1 | A TCP connection | the target |
| 2 | One DNS query and its answer, each behind a 16-bit length | zero |
| 3 | A TCP connection to the server's resolver | zero |
| 4 | The fast path, for as long as the stream lasts | zero |

The server answers each stream at once with the byte `0xa5`. yamux allows only
256 streams that the other side has not acknowledged, and a target that never
answers would hold its place for minutes. yamux wants a receive window of 256 KiB
for each stream it may open, and checks that when either number is set: the
window has to be set first.

### TCP

1. The server sends one byte: 0 connected, 1 refused, 2 unreachable.
2. Both sides send frames: a 16-bit length, then 1 to 16384 bytes.
3. A length of 0 is the regular end of one direction. A stream that ends
   without it has broken: yamux reports both as the end of the stream.

### Pings

The client sends a 32-bit number every second, and the server echoes it. The
server takes a client that is silent for longer than the limit in `server.rs`
as gone. Over QUIC, pings are datagrams, so a lost one stays lost.

### Fast path

Both sides send an offer: a 16-bit UDP port and the 32 bytes of their
certificate's BLAKE3 fingerprint. The client asks for a port, or leaves the
choice with 0. The server answers with port 0 when it cannot offer one. QUIC
streams start with the same 7 bytes.
