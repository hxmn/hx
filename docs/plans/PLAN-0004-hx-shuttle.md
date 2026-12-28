# PLAN-0004 `hx shuttle`: plan

| | |
|---|---|
| Status | 0.5.0, 0.6.0 and 0.7.0 are implemented and pass the leak tests on Linux. The macOS half of the spikes and of the leak tests has not been run, so nothing is released. Section 12 has the results and what changed on the way. |
| Date | 2026-12-21 |
| Delivers | hx 0.5.0 (locked tunnel over SSH, watchdog), 0.6.0 (TUI), 0.7.0 (QUIC fast path) |
| Builds on | hx 0.4.0 at commit `2beed69` |
| Decisions | ADR-0009 (tunnel and lock) and ADR-0010 (server helper and transports). Where section 3 differs from them, the ADRs and section 12 are right. |

Reviewers: start with section 11. It lists what the owner has decided, what
the first review changed, and what was checked against what is only assumed.

## 1. Goal

**PLAN-0004.** `hx shuttle [user@]host` sends all TCP and DNS of this computer
through an SSH server, like `sshuttle`, and makes every other way out
impossible while it runs.

| # | Requirement | Where |
|---|-------------|-------|
| 1 | TCP and DNS go through SSH; UDP and ICMP are dropped; local networks can be excluded. Any datagram goes to the local network or to the server, never elsewhere. | 3.1 to 3.4 |
| 2 | Linux and macOS. | 3.3 |
| 3 | A watchdog checks the connection. When it is lost, by default nothing is opened: no internet while hx runs. | 3.6 |
| 4 | Options to run a command and to restore the routes when the connection is dead. | 3.6 |
| 5 | SSH starts the tunnel; a faster transport is probed for. | 3.7 |
| 6 | TUI with a gping-like latency graph and traffic counters. | 3.8 |

```
$ hx shuttle me@vps.example.com --lan
 vps.example.com   UP via quic   00:42:10           lan 192.168.1.0/24
 latency ms                                  quic 24   ssh 31   loss 0%
  60 |            .
  40 |  ..       : :        ....
  20 |''  '''''''   ''''''''    ''''''''''''''''''''''''''''''''''''
      -5m                                                         now
 down  3.1 MiB/s  total 1.2 GiB  |  up  210 KiB/s  total 88 MiB
 connections 37   dns 1204   rejected udp 310  icmp 4
 18:02:11 quic is up, new connections use it
 q quit   r reconnect
```

## 2. The guarantee

While the lock is on, an IP packet may leave a physical interface only if it
matches one of these:

1. TCP to the pinned IPv4 address and port of the SSH server.
2. UDP to the pinned address and the one port of the fast path, once that
   port is negotiated (0.7.0).
3. Unicast to an allowed local network, except port 53. None are allowed by
   default, and only private ranges can be allowed (3.4).
4. What the link itself needs: DHCP, which is UDP 68 to 67 sent to
   `255.255.255.255` or to a connected private subnet. Without it the
   address is lost when the lease ends. The destination is limited because
   any program may bind port 68 (checked on macOS, section 11), and bound to
   a physical interface it could otherwise reach any host.

Everything else is dropped by the packet filter, not merely routed away.
That covers all IPv6, multicast, broadcast (also the broadcast address of an
allowed network), mDNS, IGMP, ICMP, QUIC, plain DNS to the router, and
programs that bind to a physical interface.

What the guarantee does not cover, to be stated in the README:

- Before the lock is on, and after hx has stopped, traffic flows as usual.
- ARP is not IP and is needed to reach the gateway.
- Programs running as root can bypass an IP filter with raw link-layer
  access (BPF, `AF_PACKET`), or change the filter. hx protects against
  leaks, not against malware running as root.
- If another program replaces or disables the packet filter, up to 5 seconds
  pass before hx puts it back (3.3).
- Virtual machines bridged to a physical interface at the link layer are
  not seen by the filter. Those behind NAT are.
- The server sees what an exit node sees. The local network sees the server's
  address and the traffic volume.

## 3. Design

### 3.1 How traffic is captured: a TUN device

The default route is covered by `0.0.0.0/1`, `128.0.0.0/1`, `::/1` and
`8000::/1` through a TUN device, so the original default route is never
edited. A userspace TCP/IP stack ends each TCP connection locally and
carries its bytes as one stream to the server, which opens the real
connection. There is no TCP inside TCP.

IPv6 is not tunnelled in 0.5.0. The two IPv6 routes are there so that IPv6
reaches the TUN and is refused at once, instead of waiting for a timeout on
a blocked interface.

| Packet on the TUN | Handling |
|-------------------|----------|
| TCP over IPv4 | The SYN is held until the server has connected, then accepted. A refused connection becomes a RST, so programs see the real result. |
| TCP to the pinned address and port of the server | RST. The tunnel never carries itself, even if the route that keeps ssh out of the TUN is missing for a moment. |
| A TCP segment of a connection hx does not know | RST, so connections opened before the lock end at once instead of hanging. |
| Port 53, UDP or TCP, any IPv4 destination | Sent as a DNS query to the server, which asks its own resolver (or `--dns`). |
| Other UDP, ICMP | Counted and discarded. hx answers UDP with a local ICMP "port unreachable", so browsers fall back from QUIC at once. The answer never leaves the machine. |
| Multicast, broadcast | Discarded. |
| IPv6 | Local RST or ICMPv6 unreachable, so programs fall back to IPv4 at once. |

Alternative rejected: redirect rules (`pf rdr`, `nft redirect`), as
sshuttle does. On macOS the original destination must be read back with the
`DIOCNATLOOK` ioctl, which needs `unsafe` (forbidden here), and the two
systems would need two different data paths.

Stack: `smoltcp` used directly, one socket per connection, because holding
the SYN needs control of the accept step. `ipstack` is the fallback if spike
S1 shows poor throughput.

Tunnel addresses come from `198.18.0.0/15`; startup picks a free `/30` and
fails if every candidate collides with an existing route.

hx's own ssh connection must stay out of the TUN. The plan is a host route
to the server through the original gateway, renewed when the network
changes. Spike S5 tries the alternative: `hx __shuttle-dial` binds its
socket to the physical interface. If that works without root on both
systems, the host route, its renewal and the first known limit of section 9
go away.

### 3.2 Processes and privileges

```
 user                                          root
 hx shuttle ---- unix socket ----------------- sudo hx __shuttle-root
  |  netstack, watchdog, TUI                    TUN, routes, filter, DNS
  |
  +- ssh (system OpenSSH) ===== server: hx __shuttle-server (plain user)
       `- ProxyCommand: hx __shuttle-dial <ip> <port>
```

- hx runs as the user, so `~/.ssh/config`, the agent and hardware keys work.
  Only a small helper runs as root, started with `sudo`. `sudo hx shuttle`
  is a usage error that says to drop the `sudo`.
- The helper connects to a socket in a `0700` temporary directory; hx checks
  that the peer is root. The helper opens the TUN and passes its descriptor
  over the socket. hx then moves packets without root.
- The helper accepts only typed values (addresses, prefixes, ports, policy).
  It builds all filter text and command arguments itself and runs tools
  without a shell, by absolute path found in a fixed list of directories
  (`/usr/sbin`, `/sbin`, `/usr/bin`, `/bin`), never through `PATH`. It never
  runs the user's `--exec`.
- The helper trusts the user process as little as it can. It checks the
  policy itself: local networks inside the private ranges of 3.4, one server
  endpoint, and a UDP port only on the pinned address. It checks that the
  peer on the socket is the user named by `SUDO_UID` and that the socket's
  directory belongs to that user.
- The helper ignores SIGINT, SIGHUP, SIGQUIT and SIGTSTP. A terminal sends
  these to the whole foreground process group, so on Ctrl-C or a closed
  window the helper gets them together with hx. It acts only on messages
  from hx and on the socket closing (3.6); otherwise it could die first and
  leave the machine offline when a restore was meant.
- The helper is a crate of its own, `hx-shuttle-root`, without tokio, the
  netstack or yamux (section 5). What runs as root is then bounded by a
  `Cargo.toml`, not by a convention.
- The hx binary is usually writable by the user, so a program that can
  replace it can wait for the next `sudo`. That is the exposure of an alias
  for `sudo` and crosses no new boundary; the README says so.
- hx refuses to start (exit 2) inside an SSH session, when `SSH_CONNECTION`
  is set, unless the client's address lies in a network that `--lan` or
  `--exclude` allows. The lock would cut that session, and after a crash
  nobody could reach the machine to unlock it. There is no override.
- System `ssh` rather than the `russh` library: existing configuration,
  known hosts, the agent and FIDO keys keep working, and jump hosts can
  follow later. A library would have to reimplement them.

### 3.3 The lock

One ruleset, two back ends. The rules name no interface except loopback and
the TUN, so a new Wi-Fi network or a second adapter is locked as well.

**macOS: `pf`** in the anchor `com.apple/000.hx-shuttle`. The stock main
ruleset evaluates `com.apple/*` in alphabetical order, so this anchor runs
first and `/etc/pf.conf` is not touched. `quick` makes its verdicts final.

```
pass quick on lo0 all no state
pass quick on utun9 all no state
block drop out quick proto { tcp udp } from any to any port 53
pass out quick inet proto udp from any port 68 to <hx_dhcp> port 67 no state
block drop out quick inet from any to { 224.0.0.0/4 255.255.255.255 }
block drop out quick inet from any to <hx_bcast>
pass out quick inet proto tcp from any to <hx_server> port 22 no state
pass out quick inet from any to <hx_local> no state
block drop out quick all
```

- `<hx_dhcp>` holds `255.255.255.255` and the connected private subnets,
  allowed or not: a lease is renewed by unicast to the DHCP server.
  `<hx_bcast>` holds the broadcast address of each allowed network.
  `<hx_local>` is empty without `--lan` and `--exclude`.
- pf is enabled with `pfctl -E`; the returned token is released with `-X`.
- After loading, the state table is flushed: an old state would let its
  connection skip the rules. Other pf users lose their states once.
- If the main ruleset does not evaluate `com.apple/*`, hx refuses to start.

**Linux: `nftables`**, own table `inet hx_shuttle`, loaded with one atomic
`nft -f -`. Chains on `output` and `forward` hold the same rules; a drop is
final whatever ufw or firewalld decide. `forward` covers containers and VMs
behind NAT: their traffic is tunnelled or dropped. A missing `nft` is an
error with the package name; there is no iptables fallback.

```
table inet hx_shuttle {
  set server { type ipv4_addr . inet_service; }
  set local  { type ipv4_addr; flags interval; }
  set dhcp   { type ipv4_addr; flags interval; }
  set bcast  { type ipv4_addr; }
  chain lock {
    oifname { "lo", "hxtun0" } accept
    meta l4proto { tcp, udp } th dport 53 drop
    udp sport 68 udp dport 67 ip daddr @dhcp accept
    ip daddr { 224.0.0.0/4, 255.255.255.255 } drop
    ip daddr @bcast drop
    ip daddr . tcp dport @server accept
    ip daddr @local accept
    drop
  }
  chain output  { type filter hook output  priority 0; policy drop; jump lock; }
  chain forward { type filter hook forward priority 0; policy drop; jump lock; }
  chain dns {
    type nat hook output priority -100;
    oifname != "lo" meta l4proto { tcp, udp } th dport 53 dnat ip to 198.18.0.2
  }
}
```

The `dns` chain is explained in 3.4. This text has not been through `nft`
yet; step 1 checks it with `nft -c` in the VM.

**Keeping the lock.** Other software can take the filter away: a VPN client
reloads pf or runs `pfctl -d`, and on Debian a reload of the `nftables`
service runs `flush ruleset`. Every 5 seconds the root helper checks that
the filter is enabled, that the main ruleset still reaches the anchor
(macOS), and that the rules are the ones it loaded. It does this itself,
because reading the filter needs root, and it goes on after hx has died for
as long as the lock is meant to stay. If something is gone, it loads it
again; if that fails, the state is shown as `UNLOCKED` in red.

### 3.4 DNS and local networks

The usual leak is the router: it is the default resolver, it is on the
local network, and it forwards queries to the provider. So port 53 is never
allowed out of a physical interface, even to an allowed local network. The
system must be pointed at the resolver address inside the tunnel:

- macOS: a `State:` DNS entry through `scutil`. It is held in memory and
  disappears on reboot. Its exact form is spike S2.
- Linux: `resolvectl` for the TUN link with domain `~.` when
  systemd-resolved runs; and for every system an `nft` output DNAT of port 53
  to the tunnel resolver, loopback excluded.

If this step fails, names do not resolve, but no query leaks.

Local networks:

- Only private ranges can be allowed: `10.0.0.0/8`, `172.16.0.0/12`,
  `192.168.0.0/16` and `169.254.0.0/16`. The subnet a network reports as
  connected is not trusted. A hostile Wi-Fi can hand out a lease with the
  mask `8.0.0.0/8`; those public addresses would then be "local", their
  connected route would win over the tunnel, and they would leave in the
  clear.
- `--lan` allows every connected subnet as far as it lies inside the private
  ranges, and follows network changes. A part outside them stays blocked,
  and hx prints a note. Networks that give out public or carrier-NAT
  (`100.64.0.0/10`) addresses get no local access.
- `-x, --exclude <CIDR>` allows one private network instead of all connected
  ones. A range outside the private ranges is a usage error. It is allowed
  only where a connected subnet covers it; hx adds no route, so networks
  behind the local router are not reachable in 0.5.0.
- Without either, connected subnets are blocked, not tunnelled.
- Names served only by the local router, and `.local` names, do not resolve
  while hx runs. Use addresses.

### 3.5 Connecting and the server helper

**Order.** hx first checks what needs no network: the SSH session rule of
3.2, and, without a terminal, that `sudo -n true` succeeds (3.8). Then
`ssh -G` reads the configuration, hx resolves the host and pins its IPv4
address, ssh connects, and the server helper answers. Only then does hx
start the root helper and apply lock, routes and DNS, in that order. If
anything fails before the lock, nothing was changed; if it fails later,
everything is undone. Both exit 1. Starting over a lock that a crash left
behind is described in 3.6.

**Pinned address.** No DNS exists while disconnected, so reconnecting must
not need it. hx passes its own `ProxyCommand`, `hx __shuttle-dial IP PORT`.
ssh still checks the host key under the name the user typed.

- The address is IPv4. A host with no IPv4 address is an error.
- A host whose configuration has `ProxyJump` or `ProxyCommand` is a usage
  error in 0.5.0. Reconnecting through a jump host needs the whole chain
  rebuilt so that only a pinned address is dialled; that comes in a later
  release, after it has been tried out.
- hx refuses to start if the server is reached through another VPN's tunnel
  interface: the lock would cut that VPN.

**ssh options.** `-T`, `ControlMaster=no`, `ControlPath=none`,
`ClearAllForwardings=yes`, `ForwardAgent=no`, `ForwardX11=no`,
`PermitLocalCommand=no`, `ForkAfterAuthentication=no` and
`RemoteCommand=none`; with a `RemoteCommand` in the configuration ssh would
refuse to run the helper. `ServerAliveInterval=5`, and `ServerAliveCountMax`
is `--dead-after` divided by 5, rounded up, so ssh never gives up before the
watchdog does.

**Server helper.** The server runs the same hx version as a normal user;
root is not needed there.

1. One ssh connection runs a small `sh` script that prints a marker (login
   scripts may print noise), the system, and whether
   `~/.cache/hx/shuttle/<version>-<hash>/hx` exists.
2. If not, hx sends the binary over the same connection. The script checks
   the size, makes it executable, renames it into place and prints a second
   marker. hx sends nothing more until it has read that marker: the tool
   that reads the upload may read ahead and would swallow the first bytes of
   the tunnel.
3. The script `exec`s it.

ssh hands the command to the user's login shell on the server, which may be
fish or tcsh. The command is written so that those pass it unchanged to
`sh`.

The binary is hx itself when system and architecture match and it is a
static or macOS build. Otherwise hx downloads the release archive of its own
version (static musl for Linux; about 1.4 MB for 0.4.0) before locking,
checks it against `SHA256SUMS`, and caches it. A Mac connecting to a Linux
server always takes this path, so it is the usual one, not the exception.
hx runs the system's `curl`, `tar`, and `shasum` or `sha256sum` for it, as
the user and by absolute path; a missing tool is an error that names it and
points to `--server-binary`. `--server-binary FILE` overrides the download,
and development builds need it.

Alternative rejected: `ssh -D`, which needs nothing on the server. It cannot
report refused connections properly, measure latency end to end, or offer a
faster transport. sshuttle's approach of sending Python source would mean a
second implementation in another language.

**Streams.** `yamux` over ssh's stdin and stdout. The first stream is for
control: hello, ping, counters, and later the fast path. Each other stream
starts with its target (address and port, or DNS). At most 4096 connections
are open; more are refused with a RST.

### 3.6 Watchdog

```
 Connecting -> Up <-> Degraded -> Down -> Reconnecting -> Up
```

- A ping goes out every second. Any received byte counts as life, so a busy
  link is not mistaken for a dead one.
- `Degraded` after 3 seconds of silence (display only). `Down` when ssh
  exits, or after `--dead-after` (default 15s).
- The helper watches for network changes (`route -n monitor`,
  `ip monitor`), then renews the route to the server (unless S5 removes it)
  and the tables of local networks.

On `Down`, all open connections are reset, and:

| Options | What happens |
|---------|--------------|
| none | The lock stays. hx only keeps trying to reconnect to the pinned address, after 1, 2, 4 ... 30 seconds. |
| `--exec CMD` | As above, and `sh -c CMD` runs once per outage as the user, with `HX_SHUTTLE_HOST` and `HX_SHUTTLE_REASON` set. It has no internet, since the lock is on. hx does not wait for it. |
| `--restore` | Routes, DNS and filter are restored; hx exits 1. |
| both | Restore, then run the command and wait for it, then exit 1. The command has internet. |

`--restore` exits rather than locking again after a reconnect: switching
between open and locked without notice is worse than either.

Reconnecting uses `BatchMode=yes`, so ssh never prompts underneath the TUI.
If the server wants a password, the state says so, and `r` leaves the TUI
for a normal ssh login.

**How hx ends:**

| Event | Result |
|-------|--------|
| `q`, SIGTERM, terminal closed | Restore, exit 0 |
| Ctrl-C | Restore, exit 130 |
| hx crashes or gets SIGKILL | The root helper sees the socket close without a goodbye and follows the same policy: it keeps the lock, or restores with `--restore`. |
| The root helper is killed | The filter stays, so the machine stays offline. |
| Reboot | Nothing remains. |

Ctrl-C without the TUI, and a closed terminal, reach the helper and ssh as
signals at the same moment as hx. The helper ignores them (3.2) and waits
for hx's word. ssh may die from them, which no longer matters.

**After a crash.** The helper records what it changed in a state file under
`/var/run/hx-shuttle/` before each change, together with the host as the
user typed it, the pinned address and port, and its own process id. The
file is written by root and readable by everyone. A helper whose hx has
died stays alive, keeps the lock and keeps checking it (3.3).

- `hx shuttle --unlock` stops that helper and removes everything.
- A new `hx shuttle` for the same host resumes. No DNS exists and only the
  old address is reachable, so hx takes the pinned address from the state
  file, connects under the old lock, and its new helper takes the lock over
  without a gap. A server binary that would have to be downloaded cannot
  be; the error then points to `--unlock`.
- A new `hx shuttle` for another host exits 2 and says to run
  `hx shuttle --unlock` first.

A lock file allows one instance.

### 3.7 Fast path (0.7.0)

**Choice: QUIC (`quinn`) between hx and the server helper**, not WireGuard.

| | QUIC | WireGuard |
|---|------|-----------|
| Root on the server | No | Yes for the kernel version. In userspace it needs a second TCP/IP stack there. |
| Fits the design | One QUIC stream per connection; same code above it | Carries packets; a second data path |
| Lost packet | Delays one connection | Same |
| Changes on the server | None | Interface, NAT, forwarding |

What it gains: UDP does not shorten the path, so ping on an idle, clean link
stays about the same. The gain comes under load or packet loss, when a
single ssh connection makes every stream wait for one lost packet or a full
buffer.

- The server helper opens one UDP port: `--udp-port`, or a free one from
  60001 to 60010. Many servers block this in a cloud firewall; hx then stays
  on SSH and says so once.
- Both sides create certificates for the session and exchange fingerprints
  over SSH. Only that peer is accepted.
- hx asks the root helper to allow that one port, then probes. The helper
  allows it only on the pinned address.
  After 3 answers, new connections use QUIC while its latency is no more
  than 10 ms worse than SSH, judged over 10 seconds.
- Existing connections stay where they started. If QUIC goes silent, its
  connections are reset and new ones use SSH; probing repeats every minute.
- SSH stays in charge: when it is down, the tunnel is down.
- `--transport ssh` turns the fast path off.
- Once jump hosts are supported, the fast path stays off for them: the
  target may not be reachable directly, and connecting to it would reveal
  it.

### 3.8 Display (TUI in 0.6.0)

- `ratatui`, drawn on stderr in the alternate screen: latency graph per
  transport, with gaps for lost pings; rates and totals; connections;
  rejected packets; recent events.
- `d` shows connections and DNS lookups one by one in place of the events.
  They are kept in memory only, since they tell where the user has been.
- Totals count tunnelled payload, not encryption overhead.
- `--no-tui`, or any standard stream not being a terminal, gives plain event
  lines on stderr. On exit a summary goes to stdout: duration, traffic,
  latency min/avg/max, outages.
- Without a terminal nothing may prompt. If `sudo -n true` fails, hx exits 2
  before it connects and changes nothing, like every hx command that would
  have to ask. ssh runs with `BatchMode=yes`; a failed login exits 1,
  because hx cannot tell a missing key from an unreachable server.

## 4. Command line

```
hx shuttle [OPTIONS] <[USER@]HOST[:PORT]>
hx shuttle --unlock
```

| Flag | Behaviour | From |
|------|-----------|------|
| `--lan` | Allow the connected private networks | 0.5.0 |
| `-x, --exclude <CIDR>` | Allow only this connected private network; repeatable | 0.5.0 |
| `--dns <IP>` | Resolver the server asks [default: the server's own] | 0.5.0 |
| `--dead-after <TIME>` | Silence that counts as dead [default: 15s] | 0.5.0 |
| `--exec <CMD>` | Run when the connection dies | 0.5.0 |
| `--restore` | Restore the network and exit when the connection dies | 0.5.0 |
| `--server-binary <FILE>` | hx binary to run on the server | 0.5.0 |
| `-n, --dry-run` | Print the filter rules, routes and DNS changes; change nothing, no `sudo`, no connection | 0.5.0 |
| `--unlock` | Remove what a crashed run left behind | 0.5.0 |
| `--no-tui` | Plain event lines | 0.6.0 |
| `--transport <auto\|ssh>` | `auto` probes for QUIC | 0.7.0 |
| `--udp-port <PORT>` | UDP port on the server | 0.7.0 |

Config section `[shuttle]`: `host`, `lan`, `exclude`, `dns`, `dead_after`.
Flags win; `exclude` lists are joined. `exec` and `restore` are flags only,
so weakening the lock is always visible on the command line.

`HX_CONFIG` and the config are read by the user process only, never by the
root helper.

## 5. Layout

```
  crates/hx-shuttle-root/             + all that runs as root; no terminal I/O
    src/lib.rs                          run(): hx __shuttle-root
    src/policy.rs                       Policy: what may leave; checks ranges
    src/ipc.rs                          messages, passing the TUN descriptor
    src/journal.rs                      state file
    src/guard.rs                        rechecks the filter, ignores signals
    src/{pf,nft}.rs                     Policy -> rules text
    src/{routes,resolver}_{macos,linux}.rs
  crates/hx-shuttle/                  + domain crate, no terminal I/O
    src/lib.rs                          re-exports
    src/config.rs                       ShuttleConfig
    src/state.rs                        watchdog state machine, clock passed in
    src/stats.rs                        latency history, traffic counters
    src/ssh/{config,command,bootstrap}.rs  ssh -G, arguments, helper upload
    src/fetch.rs                        server binary: curl, tar, checksum
    src/net/{tun,stack,dns,reject}.rs   packets <-> streams
    src/proto.rs                        stream headers, control messages
    src/transport/{mod,ssh,quic}.rs     Transport: open a stream, ping
    src/server.rs                       hx __shuttle-server
    src/session.rs                      puts it together; emits events
  crates/hx/
    src/commands/shuttle/{mod,plain,tui,summary}.rs   +
    src/cli.rs, main.rs, config.rs      ~ command, three hidden subcommands
    agents-help/shuttle.md              +
    tests/shuttle.rs                    +
  tests/net/                          + VM scripts, see section 8
```

`hx-shuttle` depends on `hx-shuttle-root` for `Policy` and the IPC types.
ADR-0001 forbids one domain crate depending on another; ADR-0009 amends
that rule for this one pair and says why: the root crate may depend only on
`rustix`, `ipnet`, `serde`, `serde_json`, `signal-hook` and `tun-rs`, so its
`Cargo.toml` shows what can run as root. AGENTS.md is updated in the same
step as the README.

The hidden subcommands `__shuttle-root`, `__shuttle-server` and
`__shuttle-dial` are dispatched before the config is loaded. The test
`overview_lists_every_command` must skip hidden commands.

New dependencies, each added in the step that first uses it: `tokio`,
`rustix`, `tun-rs`, `smoltcp`, `yamux`, `ipnet`, `signal-hook` (0.5.0);
`ratatui` (0.6.0); `quinn`, `rustls` with `ring`, `rcgen` (0.7.0). No HTTP
or archive crates: the download uses system tools (3.5). `clean` and the
others stay synchronous; only shuttle starts a runtime.

## 6. Spikes, before step 1

Throwaway code. Each can change the design.

| # | Question | Passes when | Otherwise |
|---|----------|-------------|-----------|
| S1 | Is `smoltcp` on a TUN fast enough, and can it hold a SYN? | 300 Mbit/s or more on one stream and 500 open connections, both systems | `ipstack`, or a custom accept step |
| S2 | Which `scutil` entry moves all lookups into the tunnel on macOS, including lookups scoped to `en0`? | `dig`, Safari and `curl` resolve; capture on `en0` shows no port 53 | Override the entry of every active service |
| S3 | Does the pf anchor hold? | Capture shows only allowed packets, through a pf reload, and also for Apple's own programs (Safari over HTTP/3, the App Store), which may take another path through the kernel | Own anchor in the main ruleset, restored on exit |
| S4 | Can the root helper pass the TUN descriptor when started by `sudo`, also with `use_pty`? Can hx read packets from it as a plain file (utun frames start with a 4-byte header)? Does the helper outlive Ctrl-C and a closed terminal? | Works on macOS and on current Debian, Ubuntu and Fedora | Linux: a TUN owned by the user (`ip tuntap add mode tun user UID`), opened by hx itself. macOS: relay packets over the socket |
| S5 | Can `hx __shuttle-dial` keep ssh out of the TUN by binding its socket to the physical interface (`IP_BOUND_IF`, `SO_BINDTODEVICE`), without root? | ssh stays up with no host route to the server, on macOS and on Linux 5.7 or later, and reconnects after a network change | The host route of 3.1 stays |
| S6 | Do the new dependencies build for all six release targets? | `cargo build --release` of a crate using them, for both musl targets too | Replace the crate that fails |

S2 and S3 run in a macOS guest VM (Tart), with packets captured on the
host, so they do not cut the owner's Mac and can be repeated. A VM cannot
show a Wi-Fi change or sleep and wake: those two are checked on the real
Mac with the owner present.

## 7. Steps

One commit each, `make check` green after each. Every step covers Linux and
macOS together; neither system is built first.

0. `docs: add ADR-0009 and ADR-0010, update the US-04 plan`, with spike
   results.

**0.5.0, locked tunnel**

1. `feat(shuttle): describe what may leave the machine`: the
   `hx-shuttle-root` crate, policy, pf and nft text.
2. `feat(shuttle): track the connection state`: state machine, statistics.
3. `feat(shuttle): carry streams over one pipe`: protocol, yamux, ping.
4. `feat(shuttle): open connections and resolve names on the server`.
5. `feat(shuttle): start the server helper over ssh`: bootstrap, download.
6. `feat(shuttle): turn packets into streams`.
7. `feat(shuttle): talk to a helper running as root`: IPC, the TUN
   descriptor, state file, signals.
8. `feat(shuttle): apply and undo the lock`: filter, routes, DNS, the
   recheck.
9. `feat(shuttle): reconnect and act on a dead connection`.
10. `feat(cli): add hx shuttle`: flags, plain output, `--dry-run`,
    `--unlock`, resuming after a crash, agent reference, changelog.
11. `test(shuttle): check for leaks in virtual machines`.
12. `docs: describe hx shuttle in the README and AGENTS.md`
13. `release: hx 0.5.0`

**0.6.0:** `feat(cli): show latency and traffic of hx shuttle`, then release.

**0.7.0:** `feat(shuttle): carry streams over QUIC`,
`feat(shuttle): probe for the fast path and switch to it`, then release.

No release before the leak tests of section 8 pass on both systems.

## 8. Testing

**`make check`**, no root and no network changes:

- Policy to pf and nft text against stored examples; public `--exclude`
  refused; port 53 blocked before local networks are allowed; a connected
  subnet that is public or wider than the private ranges opens only its
  private part; DHCP goes only to broadcast and connected private subnets.
- State machine with a fake clock: silence, busy link, exit, each row of the
  tables in 3.6.
- Netstack fed with packets from memory: held SYN, RST on refusal, RST for
  the pinned endpoint and for unknown connections, DNS to any address, UDP
  rejected, IPv6 refused.
- Client and server helper joined by an in-memory pipe, with real sockets on
  loopback.
- Bootstrap script run with a local `sh` in a temporary `HOME`, including
  login noise, a truncated upload, and nothing sent before the second
  marker; also through `fish` and `tcsh` where they are installed.
- Download with fakes in place of `curl` and `tar`: wrong checksum, missing
  tool.
- Root helper with a recording fake in place of system commands: a failure at
  each step undoes the earlier ones; a rule that disappeared is loaded
  again; a policy outside the private ranges is refused whoever sends it.
- A stale state file: the same host resumes with the pinned address, another
  host exits 2.
- Start refused with `SSH_CONNECTION` set to an address outside the allowed
  networks.

**`make test-net`**, in Linux VMs with Lima (Debian 13 and Ubuntu 24.04); not
part of `make check`. In each VM a network namespace plays the router, its
resolver, the SSH server and a site, joined to the client by a virtual
cable. Packets are captured at the far end of that cable, behind the
client's filter, and on every other interface on the way out. Meanwhile a
script sends TCP, UDP, DNS to the router, ICMP, multicast, broadcast and
IPv6, binds sockets to the physical interface, also from port 68, and sends
from a network behind NAT, like that of a container. Each of these must be
seen before the lock. After that, any packet not allowed by section 2 fails.

It is repeated while up, with the screen, with QUIC in use and blocked, after the filter was removed by hand, with ssh
killed, with the server unreachable, after a network change, after SIGKILL
of hx, of the root helper and of both, while resuming, after Ctrl-C and a
closed terminal, and with a network whose mask covers public addresses. After
exit, routes, DNS and filter must equal those from before.

**macOS**: the same script in a macOS guest VM (Tart), with packets captured
on the host. A Wi-Fi change and sleep and wake are checked by hand on the
real Mac from a short checklist, with the owner present.

**New rule for AGENTS.md:** never run `hx shuttle` without `--dry-run` on the
owner's machine unless they ask for it. It cuts the network, including the
agent's own. Use the VMs.

## 9. Known limits

- IPv6 does not work while hx runs: programs fall back to IPv4. A server or
  a site that has only IPv6 cannot be reached.
- Servers behind a jump host or a custom `ProxyCommand` are not supported
  yet.
- AirDrop, AirPlay, printer discovery, video calls over UDP, HTTP/3 and
  `ping` do not work while hx runs. Calls that can use TCP do.
- The clock is not synchronised while hx runs: NTP is UDP.
- Networks that give out public or carrier-NAT addresses get no local
  access, and neither do networks behind the local router.
- hx cannot be started over SSH from outside an allowed local network.
- Wi-Fi login pages cannot be opened: stop hx, log in, start it again.
- Servers with `ForceCommand`, no shell, or a `noexec` home cannot run the
  helper. The error says which.
- Servers must be Linux or macOS on x86_64 or aarch64.

## 10. Out of scope

Tunnelling UDP or ICMP; several servers; per-program rules; running as a
service; Windows; passwordless `sudo` setup (hx is writable by the user, so
such a rule would give away root); `--json`; `iptables`; WireGuard.

Left for a release after 0.5.0: tunnelling IPv6 and reaching a server over
it; jump hosts and custom `ProxyCommand`; `--exclude` for networks behind
the local router.

## 11. For the reviewer

### Decided by the owner on 2026-12-21

1. The local network is blocked unless `--lan` or `--exclude` allows it.
2. "By default do nothing" still allows reconnecting to the server. The lock
   stays on meanwhile.
3. If hx itself crashes, the machine stays locked until
   `hx shuttle --unlock`, unless `--restore` was given.
4. The fast path is QUIC, not WireGuard.
5. DHCP is allowed, and IPv6 neighbour discovery when an IPv6 local network
   is allowed. The second half waits for IPv6 (decision 7).
6. hx may place its own binary in `~/.cache/hx` on the server.

After the first review, the same day:

7. 0.5.0 does not tunnel IPv6. It is refused locally, and the server is
   pinned at an IPv4 address.
8. A server behind `ProxyJump` or `ProxyCommand` is a usage error in 0.5.0.
   `--endpoint` is dropped until jump hosts are supported.
9. Only `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16` and `169.254.0.0/16`
   can be allowed as local networks. `100.64.0.0/10` is not in the list.
10. `--exclude` allows a network only where it is connected. No routes are
    added in 0.5.0.
11. After a crash, a new run for the same host resumes under the old lock.
    Another host exits 2 and points to `--unlock`.
12. Spike S5 decides between a socket bound to the physical interface and
    the host route to the server.
13. The server binary is downloaded with the system's `curl` and `tar`, not
    with crates.
14. hx refuses to start in an SSH session whose client is outside the
    allowed local networks. There is no override flag.
15. The root helper is its own crate, `hx-shuttle-root`. ADR-0009 amends
    rule 2 of ADR-0001 for `hx-shuttle` depending on it.
16. Linux and macOS are built together, step by step, as planned.
17. Without a terminal, a `sudo` that would ask is exit 2 with nothing
    changed. A failed ssh login in `BatchMode` is exit 1.
18. The macOS spikes and the leak script run in a macOS guest VM first. The
    real Mac is needed only for a Wi-Fi change and for sleep and wake.

### Changed by the first review

Beyond the decisions above, the review found these and the plan now has
them:

| Finding | Where |
|---------|-------|
| `--lan` trusted the subnet that DHCP reports, so a hostile network could declare public addresses local. | 3.4 |
| The DHCP rule passed UDP 68 to 67 to any address. | 2, 3.3 |
| The broadcast address of an allowed network passed, though section 2 says unicast. | 3.3 |
| Terminal signals reach the helper and ssh together with hx; the helper could die before it restored. | 3.2, 3.6 |
| Resuming after a crash contradicted "connect first, then lock". | 3.6 |
| The recheck of the filter was described for pf only and placed in hx, which cannot read pf and may be dead. It did not look at whether pf is still enabled. | 3.3 |
| Nothing stopped the tunnel from carrying its own ssh connection. | 3.1 |
| The nft rules were not written out. | 3.3 |
| `ServerAliveCountMax=3` made ssh exit after 15 seconds whatever `--dead-after` said; a `RemoteCommand` in the configuration would have stopped the helper. | 3.5 |
| The download had no dependency to do it with. | 3.5, 5 |
| The upload could lose the first bytes of the tunnel; the login shell on the server may not be a POSIX shell. | 3.5 |
| The helper relied on the user process for the policy. | 3.2 |

### Checked on 2026-12-21, on macOS (Darwin 25.5)

- A descriptor can be sent and received over a Unix socket with `rustix`
  under `forbid(unsafe_code)`, and `tun-rs` 2.8 compiles there and lends its
  descriptor safely. Tested with a file, not with a TUN, `sudo` or Linux.
- `pfctl -n` parses the rules in 3.3, with the tables added by the review.
  They were not loaded.
- `pf.conf(5)` states the alphabetical order of `com.apple/*` and that
  `quick` ends evaluation across anchors. The stock `/etc/pf.conf` has that
  anchor.
- A program without root can bind UDP ports 67 and 68. That is why the DHCP
  rule limits the destination.
- `tun-rs`, `smoltcp`, `yamux`, `quinn` and `ratatui` resolve and build
  together on the current toolchain.

### Assumed, not checked

- Everything in section 6.
- That `yamux` keeps ping usable while a large download fills the ssh pipe.
  If not, its windows must be limited; measure in step 3.
- That the nft rules in 3.3 parse and do what the pf rules do. Step 1 runs
  them through `nft -c`; the leak tests judge the rest.
- That nft DNAT of port 53 and systemd-resolved work together.
- That hx can use a received TUN descriptor under `forbid(unsafe_code)`.
  `tun-rs` may need `unsafe` to wrap a descriptor it did not open; hx would
  then read and write it as a plain file. S4 answers this.
- That pf sees the traffic of Apple's own programs like any other. S3
  answers this.
- That a filter on IP does not see virtual machines bridged at the link
  layer. Section 2 states it as a limit; it was not tried.
- The musl release builds with `ring` and `quinn` (0.7.0). S6 covers the
  crates of 0.5.0.

### Where a second opinion helps most

1. Any packet that could pass the rules of 3.3 and is not in section 2.
2. The moments of change: locking, a network change, restore, crash.
3. The root helper as an attack surface, given that the user can write to the
   hx binary that `sudo` runs.
4. The nft rules of 3.3, which no tool has parsed and only one reviewer has
   read.

The first review answered the earlier fourth question, whether 0.5.0 was
too large: IPv6, jump hosts and routed `--exclude` were moved out of it.

## 12. Results

### Spikes, 2026-12-21

| # | Linux | macOS |
|---|-------|-------|
| S1 | Passes: 1.8 Gbit/s on one stream in each direction, 500 connections opened in 1.2 s, refused and unreachable targets reported as such | Not run |
| S2 | Does not apply | Not run |
| S3 | Does not apply | Not run. `pfctl -n` accepts the rules. |
| S4 | Passes on Debian 13 and Ubuntu 24.04 with `use_pty`: the descriptor arrives, and the helper outlives Ctrl-C and a closed terminal. Fedora not tried. | Not run |
| S5 | Passes: no host route, no root for the bound socket, reconnects after a network change. A strict `rp_filter` must be loosened. | Not run |
| S6 | Passes for both musl targets | Passes for both architectures |

### Leak tests

All scenarios of section 8 pass on Debian 13 (kernel 6.12) and Ubuntu 24.04
(kernel 6.8). None has been run on macOS.

### Open before a release

1. S1 to S5 and the leak tests on macOS, in a guest VM. The owner decided on
   2026-12-22 to do this later and to go on with 0.6.0 and 0.7.0 first.
2. A Wi-Fi change, and sleep and wake, on the real Mac with the owner.

### Changed while building

| Change | Why |
|--------|-----|
| No host route to the server | S5 passed. The first known limit is gone with it. |
| The nft verdicts fall in one chain at `postrouting`, not at `output` and `forward` | The DNAT of port 53 changes the target after the first routing decision, and only `postrouting` sees the final interface. |
| The pf rules cover incoming packets too | An inbound rule of another anchor with `keep state` would have let answers out past our rules. |
| The first address of an allowed subnet is blocked like its broadcast address | Some systems still treat it as one. |
| The helper detaches into a session of its own instead of ignoring signals | It needs no `signal-hook`, and `sudo` does not stay around. |
| One `smoltcp` interface for each connection | Finding a socket is a lookup by address, not a search through all of them. |
| Connections report their result in a message of their own; data has frames | yamux allows 256 unacknowledged streams, and reports a broken one as a regular end. |
| `blake3`, `socket2` and `tokio-util` are used as well | Name of the uploaded binary, binding to an interface, and adapting yamux to tokio. |
| Servers on port 53, or at loopback, multicast or tunnel addresses are refused | The rules for DNS and the tunnel would contradict the one for the server. |
| The hidden subcommands are handled before clap | They would have shown up in shell completions. |
| `aws-lc-rs` instead of `ring` for QUIC | `ring` has no key exchange that holds against quantum computers, and ssh has. rustls advises against it for that reason. |
| QUIC comes back only within 5 ms of ssh, and is left above 10 ms | With one limit the choice would flap near it. |
| Only answered pings count as life on QUIC | When only the way to the server was blocked, repeated packets from the server hid it for more than 12 seconds. |
| `r` closes the screen, and ssh gets the terminal | ssh reads a password from the terminal itself. |
| The display gets one second to end, then hx exits without it | `crossterm` loops forever once its terminal is gone. |
| The output of `--exec` is dropped while the screen is shown | It would be written over the screen. With `--restore` the screen is closed first. |
| The leak tests need one VM per system, not two | Guests of Lima on macOS cannot reach each other. A namespace also puts the capture behind the client's filter. |
