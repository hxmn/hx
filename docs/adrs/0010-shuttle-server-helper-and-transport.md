# ADR-0010: How `hx shuttle` reaches its server and carries connections

- Status: Accepted
- Date: 2026-12-21

## Context

The tunnel of ADR-0009 needs a counterpart on the server that opens
connections, resolves names and answers pings. The server is any machine the
user can log in to with ssh. Nothing may have to be installed there by hand,
and root is not available.

## Decision

### The system's ssh

hx runs the `ssh` program, not a library, so configuration, known hosts, the
agent and hardware keys work as usual. `ssh -G` tells hx the address; hx
resolves it once and pins the IPv4 address, because there is no DNS while
the tunnel is down. ssh still checks the host key under the name the user
typed.

hx sets the options that could get in the way (`ControlMaster`,
`RemoteCommand`, forwardings, `LocalCommand`). Two of them are unknown to
older versions of ssh and are passed only when `ssh -G` lists them. Hosts
behind `ProxyJump` or `ProxyCommand` are refused for now.

### hx runs itself on the server

- A small `sh` script reports the system and whether the binary is already
  in `~/.cache/hx/shuttle`. If not, hx sends it over the same connection;
  the script checks its size, puts it in place and starts it. The name
  contains the version and a hash, so versions do not collide.
- The binary is hx itself where system and architecture match and it is a
  static or macOS build. Otherwise hx downloads the release of its own
  version with the system's `curl` and `tar`, before the lock goes on, and
  checks it against `SHA256SUMS`.
- hx sends no tunnel data before the script has confirmed the upload: the
  program that reads the upload may read ahead.

### Streams

- `yamux` over ssh's standard input and output. The first stream carries
  control messages and pings; every other stream is one connection or DNS
  query.
- The client sends the target in a fixed header of 7 bytes. The server
  acknowledges the stream at once and reports the result of the connection
  separately: yamux allows only 256 streams that are not acknowledged, and a
  slow target would block the others.
- Data travels in frames with a length, and an empty frame ends it. yamux
  reports a broken connection as a regular end, so without this a cut
  download would look complete. A reset is passed on as a reset.

### Watchdog

A ping goes out every second, and any received byte counts as life. The
connection is dead when ssh ends or nothing arrives for `--dead-after`. hx
then reconnects after 1, 2, 4 ... 30 seconds, and never asks for a password
while doing so.

### The fast path: QUIC next to ssh

- One ssh connection makes every stream wait for one lost packet. So hx also
  connects to its helper on the server with QUIC (`quinn`), one QUIC stream
  for each connection. The code above does not know which way a stream goes.
- The client asks for it with a stream over ssh, and the port exists as long
  as that stream. The server takes `--udp-port`, or a free port from 60001 to
  60010.
- Both sides make a certificate for the session and send its BLAKE3
  fingerprint over ssh. Each accepts exactly that certificate, so nobody else
  can use the port.
- Only the hybrid key exchange X25519 with ML-KEM-768 is offered. Recent
  versions of ssh use one like it, and moving traffic to QUIC must not make
  recorded traffic easier to decrypt later. Both sides are the same version,
  so nothing older is needed. This decides the crypto library: `aws-lc-rs`,
  since `ring` has no such key exchange and rustls advises against it.
- Pings are QUIC datagrams, one a second. After 3 answers QUIC is used, if
  its median latency over 10 seconds is no more than 5 ms above that of ssh.
  It is left when it is more than 10 ms above. Open connections stay where
  they are.
- 5 seconds without an answer to a ping: QUIC is dead. Its connections are
  reset, new ones use ssh, and hx tries again every minute. Other packets do
  not count as life: when only the way to the server is blocked, the server
  goes on repeating what it sent.
- ssh stays in charge. When it dies, so does the fast path. A control stream
  or a request for a fast path is refused over QUIC.

Measured between two network namespaces of one Linux VM, up and down, in
Mbit/s:

| Link | ssh | QUIC |
|------|-----|------|
| Clean | 1812, 1958 | 4302, 4182 |
| 20 ms delay and 1 % loss on the way back | 42, 8 | 396, 19 |

## Consequences

- The server needs a writable, executable home directory and Linux or macOS
  on x86_64 or aarch64.
- Client and server always run the same version, so the protocol needs no
  compatibility between versions.
- A development build cannot download its own version; `--server-binary`
  names the file.
- The remote binary stays in the cache directory of the server: about 8 MB
  for each version.
- `aws-lc-rs` compiles C and assembly code, for each release target.
- Many servers block UDP in a firewall that hx cannot see. hx then says so
  once and stays on ssh.

## Alternatives considered

- `ssh -D`: needs nothing on the server, but a refused connection cannot be
  told from other failures, latency cannot be measured end to end, and there
  is no way to a faster path.
- Sending source code for an interpreter, as `sshuttle` does with Python: a
  second implementation in another language.
- An ssh library (`russh`): would have to reimplement configuration, agent
  and hardware keys.
- QUIC with `ring`: smaller and easier to build, but its key exchange does
  not hold against quantum computers.
- WireGuard for the fast path: needs root or a second TCP/IP stack on the
  server, and carries packets instead of streams.
- HTTP and archive crates for the download: a TLS stack for one request that
  `curl` does as well.
