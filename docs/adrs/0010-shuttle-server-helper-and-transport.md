# ADR-0010: How `hx shuttle` reaches its server and carries connections

- Status: Accepted. The fast path is planned for 0.7.0.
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

### Later: QUIC

A faster path will use QUIC between the same two programs. It keeps one
stream per connection and needs no root on the server. ssh stays in charge.

## Consequences

- The server needs a writable, executable home directory and Linux or macOS
  on x86_64 or aarch64.
- Client and server always run the same version, so the protocol needs no
  compatibility between versions.
- A development build cannot download its own version; `--server-binary`
  names the file.
- The remote binary stays in the cache directory of the server: about 5 MB
  for each version.

## Alternatives considered

- `ssh -D`: needs nothing on the server, but a refused connection cannot be
  told from other failures, latency cannot be measured end to end, and there
  is no way to a faster path.
- Sending source code for an interpreter, as `sshuttle` does with Python: a
  second implementation in another language.
- An ssh library (`russh`): would have to reimplement configuration, agent
  and hardware keys.
- WireGuard for the fast path: needs root or a second TCP/IP stack on the
  server, and carries packets instead of streams.
- HTTP and archive crates for the download: a TLS stack for one request that
  `curl` does as well.
