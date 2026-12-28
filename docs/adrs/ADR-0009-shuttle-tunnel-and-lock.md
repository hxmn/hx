# ADR-0009: How `hx shuttle` captures traffic and locks the machine

- Status: Accepted
- Date: 2026-12-21
- Amends: ADR-0001, rule 2 (one domain crate may depend on another, for one
  named pair)

## Context

PLAN-0004 asks for `hx shuttle [user@]host`: all TCP and DNS of the machine go
through an SSH server, as with `sshuttle`, and every other way out is closed
while it runs. When the connection dies, nothing opens again by itself.

So this is two things: a tunnel, and a guarantee about what may leave the
machine. The guarantee must hold while the tunnel is broken, while the
network changes, and after hx crashed. It needs root, while everything else
hx does runs as the user. The transport and the server side are ADR-0010.

## Decision

### The guarantee

While the lock is on, an IP packet may leave a physical interface only as

1. TCP to the pinned IPv4 address and port of the SSH server;
2. UDP to that address and the one port of the fast path (ADR-0010), once
   hx and the server have agreed on it;
3. unicast to an allowed local network, except port 53;
4. DHCP: UDP 68 to 67, to `255.255.255.255` or a connected private subnet.

The packet filter drops everything else: IPv6, multicast, broadcast, ICMP,
DNS to the router, sockets bound to an interface, forwarded packets.
`README.md` lists what this does not cover.

### Capture: a TUN device

- `0.0.0.0/1`, `128.0.0.0/1`, `::/1` and `8000::/1` point into a TUN device.
  The default route is never edited.
- A userspace TCP/IP stack (`smoltcp`) ends each connection locally, and its
  bytes go to the server as one stream. There is no TCP inside TCP.
- Every connection has a stack instance and a task of its own, found by its
  four-tuple. No packet is matched against thousands of sockets. The SYN is held until the server has connected, so a refused
  or unreachable target looks the same as without the tunnel.
- UDP is answered with "port unreachable", IPv6 with a reset or
  "unreachable", so programs fall back at once. Port 53 to any address is
  answered by the server's resolver.
- The device has an MTU of 9000. Its packets never leave the machine, and
  larger ones mean fewer wake-ups.

### The lock: pf and nftables

- macOS: rules in the anchor `com.apple/000.hx-shuttle`, which the stock
  ruleset evaluates first. Linux: a table `inet hx_shuttle` of its own,
  replaced in one transaction.
- The rules name no interface but loopback and the TUN device, so a new
  network is locked too.
- On Linux the verdicts fall in one chain at `postrouting`. Sent and
  forwarded packets both pass it, and it is the only place where the
  outgoing interface is final: the DNAT that catches port 53 changes the
  target after the first routing decision.
- On macOS the rules also cover what comes in. pf evaluates each direction,
  and an inbound rule of another anchor that keeps state would let the
  answers out past our outbound rules.
- Only `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16` and `169.254.0.0/16`
  can be opened as local networks, and only where they are connected. What a
  network claims about its size is not trusted. The network address of a
  local network is closed like its broadcast address: it is an old form of it.
- The port of the fast path is opened on request of hx while the lock is on.
  The helper accepts one port from 1024 on, only on the pinned address, and
  closes it when the ssh connection or hx is gone.
- Order: the filter first, then routes and DNS. Undoing runs backwards.

### No route to the server

`hx __shuttle-dial`, the `ProxyCommand` of hx's own ssh, binds its socket to
the physical interface. That needs no root on Linux 5.7 or later and on
macOS. So there is no host route to keep up to date, and other ports of the
server's address stay reachable through the tunnel.

With a strict reverse path filter Linux drops the answers to such a socket.
hx sets `rp_filter` from 1 to 2 (loose) on the affected interfaces and puts
the old value back.

### Two processes, two crates

- hx runs as the user. A helper, `hx __shuttle-root`, is started with
  `sudo`; it opens the TUN device, applies the lock and passes the device's
  descriptor to hx over a Unix socket.
- The helper starts a copy of itself in a session of its own, and `sudo`
  returns. Signals of the terminal never reach that copy, so Ctrl-C or a
  closed window cannot kill it before it has restored the network.
- It accepts typed values only, checks the policy again itself, builds every
  rule and argument itself, and runs system tools by absolute path without a
  shell. It checks who owns the socket, and hx checks that the peer is root.
- `hx` looks for its hidden subcommands before clap sees the arguments. They
  read no config and no environment, and do not show up in completions.
- It closes its copy of the device. When hx dies, the device and its routes
  are gone, and the filter stays.
- It is a crate of its own, `hx-shuttle-root`, so that its `Cargo.toml`
  bounds what runs as root: no async runtime, no network stack.
  `hx-shuttle` depends on it for the policy and message types. This is the
  one exception to rule 2 of ADR-0001.

### Keeping it, and undoing it

- Every 5 seconds, and when the network changes, the helper compares the
  filter with what it loaded and repairs it.
- Each change is written to `/var/run/hx-shuttle/state.json` before it is
  made. A run that crashed can be undone (`hx shuttle --unlock`) or resumed
  (the same command again), and a reboot clears both the file and the lock.
- When hx dies without a goodbye, the helper keeps the lock, or restores
  with `--restore`.
- The helper of a crashed run is told to end by its process id. It holds the
  lock file, so it is alive and the id is still its own.
- What only shows the tunnel cannot stop it: a display that fails or panics
  is given up, and the session goes on. ssh reads a password from the terminal
  itself, so the screen is closed while it may ask.

## Consequences

- IPv6 does not work while hx runs. Neither do UDP and ping.
- Programs need no configuration, and none can opt out.
- pf states are flushed when the lock goes on; other users of pf lose theirs
  once.
- On Linux, `nft` and `ip` are required. There is no iptables fallback.
- The hx binary is usually writable by its user, so whoever can replace it
  can wait for the next `sudo`. An alias for `sudo` has the same exposure.
- `make check` cannot show that the lock holds. `make test-net` does, in
  Linux VMs: it captures packets behind the filter while programs try every
  way out.

## Alternatives considered

- Redirect rules as in `sshuttle` (`pf rdr`, `nft redirect`). On macOS the
  original target must be read with an ioctl that needs `unsafe`, and the
  two systems would need two data paths.
- A host route to the server through the old gateway. It must be renewed at
  each network change, and it blocks the other ports of that address.
- Chains at `output` and `forward`, as first planned. They see the interface
  from before the DNAT.
- One `smoltcp` interface for all connections. It finds the socket of each
  packet by a linear search, and one lock would serve all of them.
- Running all of hx as root. The user's ssh configuration, agent and
  hardware keys would not work, and far more code would run as root.
- Ignoring signals in the helper with `signal-hook`. A new session needs no
  dependency and also covers signals sent to the process group.
- Opening the network when the tunnel dies. The owner decided against it;
  `--restore` asks for it.
