## hx shuttle

Sends all TCP and DNS of this computer through an SSH server, and blocks
every other way out while it runs. It changes the packet filter, the routes
and the DNS settings, and undoes that when it ends.

**Agents must not start it unless the user asks for exactly that.** It cuts
every direct connection of the machine, including the agent's own, and it
runs until it is stopped. `--dry-run` is safe.

### Synopsis

```
hx shuttle [OPTIONS] [[USER@]HOST[:PORT]]
hx shuttle --unlock
```

### Arguments and flags

| Flag | Effect |
|------|--------|
| `[USER@]HOST[:PORT]` | The SSH server. Names from `~/.ssh/config` work. Default: `host` in the config file. |
| `--lan` | Allow every connected private network. |
| `--exclude <CIDR>`, `-x` | Allow this private network, where it is connected. Repeatable. |
| `--dns <IP>` | Resolver that the server asks. Default: the resolvers in the server's `/etc/resolv.conf`. |
| `--dead-after <TIME>` | Silence after which the connection counts as dead: a number and `s` or `m`, from `3s` to `60m`. Default: `15s`. |
| `--exec <CMD>` | Run `sh -c CMD` as the user when the connection dies. |
| `--restore` | When the connection dies, restore the network and exit with code 1. |
| `--server-binary <FILE>` | The hx binary to run on the server. |
| `--transport <WAY>` | `auto` (default): ssh, and QUIC next to it where that works and is not slower. `ssh`: only ssh. |
| `--udp-port <PORT>` | UDP port of the server for QUIC, from 1024. Default: a free one from 60001 to 60010. |
| `--no-tui` | Print event lines instead of showing the screen. |
| `--dry-run`, `-n` | Print the packet filter rules, the routes and the DNS changes on stdout. Changes nothing, needs no root and does not connect to the server. |
| `--unlock` | Undo what a crashed run left behind. Takes no other argument. |

### What passes

| Traffic | What happens |
|---------|--------------|
| TCP over IPv4 | Goes through the server. A refused connection is refused here too. |
| DNS (port 53, UDP and TCP), to any address | Answered by the server's resolver. |
| Other UDP, ICMP | Blocked. UDP is answered with "port unreachable". |
| IPv6 | Blocked, with an answer, so programs fall back to IPv4. |
| Local networks | Blocked, unless `--lan` or `--exclude` allows them. DNS to them stays blocked. |

`--lan` and `--exclude` open only addresses in `10.0.0.0/8`,
`172.16.0.0/12`, `192.168.0.0/16` and `169.254.0.0/16`, whatever the network
says about itself. An `--exclude` outside these ranges is an invalid
invocation.

### QUIC

With `--transport auto`, the helper on the server opens a UDP port, and hx
opens the packet filter for that one port of the server. If QUIC answers and
is at most a few milliseconds slower than ssh, new connections use it. It
helps when packets get lost or a download fills the line, since connections
then do not wait for each other. Both sides know each other's certificate
through ssh. When QUIC goes silent for 5 seconds, its connections are reset
and new ones use ssh; hx tries it again every minute.

A firewall in front of the server often blocks UDP. hx says so once and stays
on ssh. ssh is always in charge: when it dies, the tunnel is down.

### When the connection dies

| Flags | What happens |
|-------|--------------|
| none | The lock stays: no internet. hx reconnects after 1, 2, 4 ... 30 seconds, until it succeeds or is stopped. |
| `--exec CMD` | The same, and CMD runs once per outage. It has no internet. |
| `--restore` | The network is restored; exit code 1. |
| both | The network is restored, CMD runs to its end, then exit code 1. |

CMD gets `HX_SHUTTLE_HOST` and `HX_SHUTTLE_REASON` in its environment.

When hx itself crashes, the machine stays locked (or is restored, with
`--restore`). `hx shuttle --unlock` undoes the lock; the same `hx shuttle`
command resumes under it, and if that fails the lock stays. A reboot undoes
it too.

### Requirements

- `sudo` on this computer. Do not run `sudo hx shuttle`: hx starts a small
  helper with `sudo` itself. Linux also needs `nft` and `ip`.
- An SSH server with Linux or macOS on x86_64 or aarch64, an IPv4 address,
  and no `ProxyJump` or `ProxyCommand` in the ssh configuration. Root is not
  needed there.
- hx runs a copy of itself on the server, kept in `~/.cache/hx/shuttle`. If
  the server's system is different, hx downloads the release of its own
  version from GitHub first.

Outside a terminal nothing may ask: `sudo` must work without a password
(otherwise exit code 2, nothing changed), and ssh runs with `BatchMode=yes`.

Inside an SSH session hx refuses to start (exit code 2) unless the client's
address is in an allowed local network, because the lock would cut the
session. The error prints commands to run instead. On a directly connected
private network that is the same command with the `--exclude` that keeps the
session. For any other client, such as one behind a VPN or a router, no flag
helps: the error prints an `ssh -D` proxy, which is safe there but locks
nothing, and the command to run on the machine's own screen.

### Output and exit codes

In a terminal, hx shows a screen on stderr: a graph of the latency,
traffic, connections, rejected packets and recent events. `q` quits, and `r`
connects again with an ssh that may ask for a password. The output of
`--exec` is not shown there, except with `--restore`, when the screen is
closed first.

`d` shows details in place of the events, and hides them again:

- Connections, the busiest first: name and port of the target, way (ssh or
  QUIC), time open or state, rate, bytes down and up. From 110 columns on
  also the address and the program's port, which `lsof -nP -iTCP:<PORT>`
  turns into the program. Ended connections stay for 5 seconds. The name is
  the one last looked up for the address; without one the address is shown.
- The latest DNS lookups: name, type, time taken and answer. Not listed are
  lookups over TCP, lookups while the tunnel is down, answers from a cache
  of the system, and encrypted DNS, which is a connection like any other.

These details are kept in memory only, and are not available with `--no-tui`.

With `--no-tui`, or when stdin, stdout or stderr is no terminal, events go to
stderr, one line each, with the time since the start. The summary at the end
always goes to stdout.

| Code | Meaning |
|------|---------|
| 0 | Stopped by `q`, SIGTERM or a closed terminal; the network is restored. |
| 1 | The start failed, the connection died with `--restore`, or restoring failed. The message says if the machine is still locked. |
| 2 | Invalid invocation; nothing changed. |
| 130 | Stopped by Ctrl-C; the network is restored. |

### Config

```toml
[shuttle]
host = "me@vps.example.com"
lan = false
exclude = ["192.168.1.0/24"]
dns = "9.9.9.9"
dead_after = "15s"
```

Flags win over the config; the `exclude` lists are joined. `--exec` and
`--restore` have no config key.
