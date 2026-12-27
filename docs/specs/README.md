# Specifications

Contracts hx has with the world outside its code: facts about the tools and
systems it relies on, and formats that other processes or versions read.

| File | Content |
|------|---------|
| [git.md](git.md) | How hx runs git, and what git does unasked |
| [ssh.md](ssh.md) | ssh, sshd and sudo |
| [ip.md](ip.md) | Rules of IP, TCP, ICMP and DNS that hx keeps |
| [macos.md](macos.md) | App bundles, pf, interfaces and routes, the TUN device |
| [linux.md](linux.md) | nftables, the reverse path filter, interfaces |
| [shuttle-protocol.md](shuttle-protocol.md) | hx and its server helper |
| [shuttle-root.md](shuttle-root.md) | hx and its root helper, `state.json` |

Described elsewhere:

- Flags, exit codes, config keys and JSON reports: `crates/hx/agents-help/`,
  which hx prints with `--agents-help`.
- The file of the hash cache: [ADR-0008](../adrs/0008-dedup-matching-cache-and-replacement.md).
