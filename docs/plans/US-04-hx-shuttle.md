# US-04 `hx shuttle`: plan

| | |
|---|---|
| Status | Draft, waiting for review. Nothing is implemented. |
| Date | 2026-12-21 |
| Delivers | hx 0.5.0 (locked tunnel over SSH, watchdog), 0.6.0 (TUI), 0.7.0 (QUIC fast path) |
| Builds on | hx 0.4.0 at commit `2beed69` |
| Decisions | Section 3. Step 0 turns them into ADR-0009 (tunnel and lock) and ADR-0010 (server helper and transports). |

Reviewers: start with section 11. It lists the choices that need the owner's
word, and what was checked against what is only assumed.

## 1. Goal

**US-04.** `hx shuttle [user@]host` sends all TCP and DNS of this computer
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

1. TCP to the pinned address and port of the SSH server, or of the first
   jump host.
2. UDP to the pinned address and the one port of the fast path, once that
   port is negotiated (0.7.0).
3. Unicast to an allowed local network, except port 53. None are allowed by
   default.
4. What the link itself needs: DHCP (UDP 68 to 67), and, only when an IPv6
   local network is allowed, neighbour discovery (ICMPv6 133 to 136 with hop
   limit 255). Without DHCP the address is lost when the lease ends.

Everything else is dropped by the packet filter, not merely routed away.
That covers multicast, broadcast, mDNS, IGMP, ICMP, QUIC, plain DNS to the
router, and programs that bind to a physical interface.

What the guarantee does not cover, to be stated in the README:

- Before the lock is on, and after hx has stopped, traffic flows as usual.
- ARP is not IP and is needed to reach the gateway.
- Programs running as root can bypass an IP filter with raw link-layer
  access (BPF, `AF_PACKET`), or change the filter. hx protects against
  leaks, not against malware running as root.
- The server sees what an exit node sees. The local network sees the server's
  address and the traffic volume.

## 3. Design

### 3.1 How traffic is captured: a TUN device

The default route is covered by `0.0.0.0/1`, `128.0.0.0/1`, `::/1` and
`8000::/1` through a TUN device, so the original default route is never
edited. A userspace TCP/IP stack ends each TCP connection locally and
carries its bytes as one stream to the server, which opens the real
connection. There is no TCP inside TCP.

| Packet on the TUN | Handling |
|-------------------|----------|
| TCP | The SYN is held until the server has connected, then accepted. A refused connection becomes a RST, so programs see the real result. |
| Port 53, UDP or TCP, any destination | Sent as a DNS query to the server, which asks its own resolver (or `--dns`). |
| Other UDP, ICMP | Counted and discarded. hx answers UDP with a local ICMP "port unreachable", so browsers fall back from QUIC at once. The answer never leaves the machine. |
| Multicast, broadcast | Discarded. |
| IPv6 when the server has none | Local RST or ICMPv6 unreachable, so programs fall back to IPv4 quickly. |

Alternative rejected: redirect rules (`pf rdr`, `nft redirect`), as
sshuttle does. On macOS the original destination must be read back with the
`DIOCNATLOOK` ioctl, which needs `unsafe` (forbidden here), and the two
systems would need two different data paths.

Stack: `smoltcp` used directly, one socket per connection, because holding
the SYN needs control of the accept step. `ipstack` is the fallback if spike
S1 shows poor throughput.

Tunnel addresses come from `198.18.0.0/15`; startup picks a free `/30` and
fails if every candidate collides with an existing route.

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
  It builds all filter text and command arguments itself and runs tools by
  absolute path, never through a shell. It never runs the user's `--exec`.
- System `ssh` rather than the `russh` library: existing configuration, jump
  hosts, known hosts and FIDO keys keep working. A library would have to
  reimplement them.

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
pass out quick inet proto udp from any port 68 to any port 67 no state
block drop out quick inet from any to { 224.0.0.0/4 255.255.255.255 }
pass out quick inet proto tcp from any to <hx_server> port 22 no state
pass out quick inet from any to <hx_local> no state
block drop out quick all
```

- pf is enabled with `pfctl -E`; the returned token is released with `-X`.
- After loading, the state table is flushed: an old state would let its
  connection skip the rules. Other pf users lose their states once.
- If the main ruleset does not evaluate `com.apple/*`, hx refuses to start.
  The watchdog rechecks this and the anchor's contents every 5 seconds,
  since other VPN software may reload pf. If they are gone, the helper
  reloads them; if that fails, the state is shown as `UNLOCKED` in red.

**Linux: `nftables`**, own table `inet hx_shuttle`, loaded with one atomic
`nft -f -`. Chains on `output` and `forward` hold the same rules; a drop is
final whatever ufw or firewalld decide. `forward` covers containers and VMs:
their traffic is tunnelled or dropped. A missing `nft` is an error with the
package name; there is no iptables fallback.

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

- `--lan` allows the subnets that are directly connected, and follows
  network changes.
- `-x, --exclude <CIDR>` allows a named private network, with a route
  through the original gateway if it is not connected. Public ranges are a
  usage error, because they would break the guarantee.
- Without either, connected subnets are blocked, not tunnelled.
- Names served only by the local router, and `.local` names, do not resolve
  while hx runs. Use addresses.

### 3.5 Connecting and the server helper

**Order.** `ssh -G` reads the configuration, hx resolves the first hop and
pins its address, ssh connects, and the server helper answers. Only then
does hx start the root helper and apply lock, routes and DNS, in that order.
If anything fails before the lock, nothing was changed; if it fails later,
everything is undone. Both exit 1.

**Pinned address.** No DNS exists while disconnected, so reconnecting must
not need it. hx passes its own `ProxyCommand`, `hx __shuttle-dial IP PORT`.
ssh still checks the host key under the name the user typed.

- `ProxyJump` chains become nested commands; only the first hop is dialled.
- For a custom `ProxyCommand` hx cannot know the address, so the user must
  pass `--endpoint IP:PORT`; otherwise it is a usage error.
- hx refuses to start if the server is reached through another VPN's tunnel
  interface: the lock would cut that VPN.

**ssh options.** `-T`, `ControlMaster=no`, `ControlPath=none`,
`ClearAllForwardings=yes`, `ServerAliveInterval=5`, `ServerAliveCountMax=3`.

**Server helper.** The server runs the same hx version as a normal user;
root is not needed there.

1. One ssh connection runs a small `sh` script that prints a marker (login
   scripts may print noise), the system, and whether
   `~/.cache/hx/shuttle/<version>-<hash>/hx` exists.
2. If not, hx sends the binary over the same connection. The script checks
   the size, makes it executable and renames it into place.
3. The script `exec`s it.

The binary is hx itself when system and architecture match and it is a
static or macOS build. Otherwise hx downloads the release archive of its own
version (static musl for Linux; about 1.4 MB for 0.4.0) before locking,
checks it against `SHA256SUMS`, and caches it. `--server-binary FILE`
overrides this, and development builds need it.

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
  `ip monitor`), then renews the route to the server and the `--lan` list.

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

After a crash, `hx shuttle --unlock` removes everything. The helper records
what it changed in a root-owned state file under `/var/run/hx-shuttle/`
before each change. A new `hx shuttle` finds the file, replaces the lock
without a gap and cleans up. A lock file allows one instance.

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
- hx asks the root helper to allow that one address and port, then probes.
  After 3 answers, new connections use QUIC while its latency is no more
  than 10 ms worse than SSH, judged over 10 seconds.
- Existing connections stay where they started. If QUIC goes silent, its
  connections are reset and new ones use SSH; probing repeats every minute.
- SSH stays in charge: when it is down, the tunnel is down.
- `--transport ssh` turns the fast path off.
- With a jump host or `--endpoint` the fast path is off: the target may not
  be reachable directly, and connecting to it would reveal it.

### 3.8 Display (TUI in 0.6.0)

- `ratatui`, drawn on stderr in the alternate screen: latency graph per
  transport, with gaps for lost pings; rates and totals; connections;
  rejected packets; recent events.
- Totals count tunnelled payload, not encryption overhead.
- `--no-tui`, or any standard stream not being a terminal, gives plain event
  lines on stderr. On exit a summary goes to stdout: duration, traffic,
  latency min/avg/max, outages.
- Without a terminal nothing may prompt: `sudo -n` and `BatchMode=yes`, and
  a failure exits 1 with the reason.

## 4. Command line

```
hx shuttle [OPTIONS] <[USER@]HOST[:PORT]>
hx shuttle --unlock
```

| Flag | Behaviour | From |
|------|-----------|------|
| `--lan` | Allow directly connected networks | 0.5.0 |
| `-x, --exclude <CIDR>` | Allow a private network; repeatable | 0.5.0 |
| `--dns <IP>` | Resolver the server asks [default: the server's own] | 0.5.0 |
| `--dead-after <TIME>` | Silence that counts as dead [default: 15s] | 0.5.0 |
| `--exec <CMD>` | Run when the connection dies | 0.5.0 |
| `--restore` | Restore the network and exit when the connection dies | 0.5.0 |
| `--endpoint <IP:PORT>` | Address to allow with a custom `ProxyCommand` | 0.5.0 |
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
  crates/hx-shuttle/                  + domain crate, no terminal I/O
    src/lib.rs                          re-exports
    src/config.rs                       ShuttleConfig
    src/policy.rs                       Policy: what may leave; checks CIDRs
    src/state.rs                        watchdog state machine, clock passed in
    src/stats.rs                        latency history, traffic counters
    src/ssh/{config,command,bootstrap}.rs  ssh -G, arguments, helper upload
    src/net/{tun,stack,dns,reject}.rs   packets <-> streams
    src/proto.rs                        stream headers, control messages
    src/transport/{mod,ssh,quic}.rs     Transport: open a stream, ping
    src/server.rs                       hx __shuttle-server
    src/root/{mod,ipc,journal}.rs       hx __shuttle-root, state file
    src/root/{pf,nft}.rs                Policy -> rules text
    src/root/{routes,resolver}_{macos,linux}.rs
    src/session.rs                      puts it together; emits events
  crates/hx/
    src/commands/shuttle/{mod,plain,tui,summary}.rs   +
    src/cli.rs, main.rs, config.rs      ~ command, three hidden subcommands
    agents-help/shuttle.md              +
    tests/shuttle.rs                    +
  tests/net/                          + VM scripts, see section 8
```

The hidden subcommands `__shuttle-root`, `__shuttle-server` and
`__shuttle-dial` are dispatched before the config is loaded. The test
`overview_lists_every_command` must skip hidden commands.

New dependencies, each added in the step that first uses it: `tokio`,
`rustix`, `tun-rs`, `smoltcp`, `yamux`, `ipnet` (0.5.0); `ratatui` (0.6.0);
`quinn`, `rustls` with `ring`, `rcgen` (0.7.0). `clean` and the others stay
synchronous; only shuttle starts a runtime.

## 6. Spikes, before step 1

Throwaway code. Each can change the design.

| # | Question | Passes when | Otherwise |
|---|----------|-------------|-----------|
| S1 | Is `smoltcp` on a TUN fast enough, and can it hold a SYN? | 300 Mbit/s or more on one stream and 500 open connections, both systems | `ipstack`, or a custom accept step |
| S2 | Which `scutil` entry moves all lookups into the tunnel on macOS, including lookups scoped to `en0`? | `dig`, Safari and `curl` resolve; capture on `en0` shows no port 53 | Override the entry of every active service |
| S3 | Does the pf anchor hold? | Capture on `en0` shows only allowed packets, through sleep, Wi-Fi change and a pf reload | Own anchor in the main ruleset, restored on exit |
| S4 | Can the root helper pass the TUN descriptor when started by `sudo`, also with `use_pty`? | Works on macOS and on current Debian, Ubuntu and Fedora | Relay packets over the socket |

S2 and S3 need a real Mac and the owner present, as they cut its network.

## 7. Steps

One commit each, `make check` green after each.

0. `docs: add ADR-0009, ADR-0010 and the US-04 plan`, with spike results.

**0.5.0, locked tunnel**

1. `feat(shuttle): describe what may leave the machine`: policy, pf and nft
   text.
2. `feat(shuttle): track the connection state`: state machine, statistics.
3. `feat(shuttle): carry streams over one pipe`: protocol, yamux, ping.
4. `feat(shuttle): open connections and resolve names on the server`.
5. `feat(shuttle): start the server helper over ssh`.
6. `feat(shuttle): turn packets into streams`.
7. `feat(shuttle): apply and undo the lock as root`: IPC, state file, routes,
   DNS.
8. `feat(shuttle): reconnect and act on a dead connection`.
9. `feat(cli): add hx shuttle`: flags, plain output, `--dry-run`, `--unlock`,
   agent reference, changelog.
10. `test(shuttle): check for leaks in virtual machines`.
11. `docs: describe hx shuttle in the README and AGENTS.md`
12. `release: hx 0.5.0`

**0.6.0:** `feat(cli): show latency and traffic of hx shuttle`, then release.

**0.7.0:** `feat(shuttle): carry streams over QUIC`,
`feat(shuttle): probe for the fast path and switch to it`, then release.

No release before the leak tests of section 8 pass on both systems.

## 8. Testing

**`make check`**, no root and no network changes:

- Policy to pf and nft text against stored examples; public `--exclude`
  refused; port 53 blocked before local networks are allowed.
- State machine with a fake clock: silence, busy link, exit, each row of the
  tables in 3.6.
- Netstack fed with packets from memory: held SYN, RST on refusal, DNS to any
  address, UDP rejected, IPv6 fallback.
- Client and server helper joined by an in-memory pipe, with real sockets on
  loopback.
- Bootstrap script run with a local `sh` in a temporary `HOME`, including
  login noise and a truncated upload.
- Root helper with a recording fake in place of system commands: a failure at
  each step undoes the earlier ones.

**`make test-net`**, in two Linux VMs (client and server) with Lima; not part
of `make check`. Packets are captured outside the client while a script
sends TCP, UDP, DNS to the router, ICMP, multicast and IPv6, and binds
sockets to the physical interface. Any packet not allowed by section 2
fails. It is repeated while connecting, up, with ssh killed, with the server
unreachable, after SIGKILL of hx and of the helper, after a network change,
and after exit, when routes, DNS and filter must equal those from before.

**macOS**: the same script, run by hand from a checklist, with a second
machine capturing.

**New rule for AGENTS.md:** never run `hx shuttle` without `--dry-run` on the
owner's machine unless they ask for it. It cuts the network, including the
agent's own. Use the VMs.

## 9. Known limits

- Other ports on the server's own address are blocked, for example a website
  on the same machine. Its route must bypass the tunnel.
- AirDrop, AirPlay, printer discovery, video calls over UDP, HTTP/3 and
  `ping` do not work while hx runs. Calls that can use TCP do.
- Wi-Fi login pages cannot be opened: stop hx, log in, start it again.
- Servers with `ForceCommand`, no shell, or a `noexec` home cannot run the
  helper. The error says which.
- Servers must be Linux or macOS on x86_64 or aarch64.

## 10. Out of scope

Tunnelling UDP or ICMP; several servers; per-program rules; running as a
service; Windows; passwordless `sudo` setup (hx is writable by the user, so
such a rule would give away root); `--json`; `iptables`; WireGuard.

## 11. For the reviewer

### Decisions for the owner

| # | Question | Plan assumes |
|---|----------|--------------|
| 1 | Is the local network blocked unless `--lan` is given? | Yes. "Allow to exclude" was read as opt-in. |
| 2 | Does "by default do nothing" still allow reconnecting? | Yes. It touches only the server's address, and the lock stays. |
| 3 | If hx itself crashes, stay locked? | Yes, until `hx shuttle --unlock`. The other choice is convenient but leaks. |
| 4 | Is QUIC acceptable in place of WireGuard? | Yes, for the reasons in 3.7. |
| 5 | Are DHCP, and IPv6 neighbour discovery with an IPv6 local network, acceptable exceptions? | Yes. The link fails without them. |
| 6 | May hx place its own binary in `~/.cache/hx` on the server? | Yes. |

### Checked on 2026-12-21, on macOS (Darwin 25.5)

- A descriptor can be sent and received over a Unix socket with `rustix`
  under `forbid(unsafe_code)`, and `tun-rs` 2.8 compiles there and lends its
  descriptor safely. Tested with a file, not with a TUN, `sudo` or Linux.
- `pfctl -n` parses the rules in 3.3. They were not loaded.
- `pf.conf(5)` states the alphabetical order of `com.apple/*` and that
  `quick` ends evaluation across anchors. The stock `/etc/pf.conf` has that
  anchor.
- `tun-rs`, `smoltcp`, `yamux`, `quinn` and `ratatui` resolve and build
  together on the current toolchain.

### Assumed, not checked

- Everything in section 6.
- That `yamux` keeps ping usable while a large download fills the ssh pipe.
  If not, its windows must be limited; measure in step 3.
- That `ssh -G` output is enough to rebuild `ProxyJump` chains with per-host
  users, ports and keys.
- That nft DNAT of port 53 and systemd-resolved work together.
- The musl release builds with `ring` and `quinn`.

### Where a second opinion helps most

1. Any packet that could pass the rules of 3.3 and is not in section 2.
2. The moments of change: locking, a network change, restore, crash.
3. The root helper as an attack surface, given that the user can write to the
   hx binary that `sudo` runs.
4. Whether 0.5.0 is still too large and should be split.
