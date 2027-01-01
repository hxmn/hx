# Specifications

Contracts hx has with the world outside its code: facts about the tools and
systems it relies on, and formats that other processes or versions read.

| File | Content |
|------|---------|
| [SPEC-0001-git.md](SPEC-0001-git.md) | How hx runs git, and what git does unasked |
| [SPEC-0002-ssh.md](SPEC-0002-ssh.md) | ssh, sshd and sudo |
| [SPEC-0003-ip.md](SPEC-0003-ip.md) | Rules of IP, TCP, ICMP and DNS that hx keeps |
| [SPEC-0004-macos.md](SPEC-0004-macos.md) | App bundles, pf, interfaces and routes, the TUN device |
| [SPEC-0005-linux.md](SPEC-0005-linux.md) | nftables, the reverse path filter, interfaces |
| [SPEC-0006-shuttle-protocol.md](SPEC-0006-shuttle-protocol.md) | hx and its server helper |
| [SPEC-0007-shuttle-root.md](SPEC-0007-shuttle-root.md) | hx and its root helper, `state.json` |
| [SPEC-0008-disks.md](SPEC-0008-disks.md) | Block devices, smartctl, diskutil |
| [SPEC-0009-forges.md](SPEC-0009-forges.md) | The APIs of GitHub and GitLab, gh, glab, curl |
| [SPEC-0010-media-dates.md](SPEC-0010-media-dates.md) | Dates in photos, videos and file names |

Described elsewhere:

- Flags, exit codes, config keys and JSON reports: `crates/hx/agents-help/`,
  which hx prints with `--agents-help`.
- The file of the hash cache: [ADR-0008](../adrs/ADR-0008-dedup-matching-cache-and-replacement.md).
