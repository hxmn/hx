# Terms

The words hx uses, in code and in documentation. A term means the same thing
everywhere. Add a new one here before using it (`docs/CONVENTIONS.md`,
rule 1).

## Abbreviations

These are established and need not be spelled out: `args`, `config`, `cx` (a
context), `dir`, `env`, `f` (in `fmt`), `fd` (file descriptor), `id`, `io`,
`len`, `max`, `min`, `os`, `pid`, `stderr`, `stdin`, `stdout`, `uid`, `vcs`
(version control), `x`/`y`; the units `secs`, `millis` and `nanos` of
`std::time::Duration`; and the names of protocols and system interfaces, such
as `dhcp`, `dns`, `icmp`, `ip`, `lan`, `mtu`, `nft`, `pf`, `quic`,
`rp_filter`, `ssh`, `syn`, `tcp`, `tls`, `tun`, `udp`, `xdg`.

## All commands

| Term | Meaning |
|------|---------|
| age | The time since the last modification. |
| artifact, item, match | What one row of a listing stands for: in `hx clean`, `hx mac-clean` and `hx dedup`. With `hx clean --zero-bytes` it is a zero file. |
| listing | The table a command prints before it acts. |
| meta flag | A flag that describes hx itself instead of running a command: `--changelog`, `--agents-help`. |
| note | A line on stderr about something the user may want to know. |
| outcome | What happened to one listed thing. |
| report | The one JSON object that `--json` prints. |
| root | A directory a scan starts from. In `hx shuttle` also the user root, see "root helper". |
| run mode | What a destructive command does after its listing: a dry run, everything, or ask. |
| scan | The search below the roots, and its result. |
| warning | Something a scan could not read, and why. |

## `hx clean`

| Term | Meaning |
|------|---------|
| artifact | A directory that a rule identified as regenerable. |
| git guard | The check that git tracks no file in an artifact, or not the zero file itself. |
| marker | A file next to a directory that confirms a rule's match. An *inner marker* is inside it. |
| project | The parent directory of an artifact. |
| rule | Directory names, and the markers that confirm them. |
| scanned file | A regular file that a walk found. |
| zero file | A file that is not empty and has no byte other than zero. |

## `hx mac-clean`

| Term | Meaning |
|------|---------|
| app dir | A directory that is searched for installed apps. |
| bundle | An app, extension or service: a directory with an `Info.plist`. |
| bundle id | The reverse-DNS identifier of a bundle, such as `com.example.Editor`. |
| candidate | An entry of a location that may become an item. |
| fresh leftover | A leftover held back because its vendor was active within the age limit. |
| item | One entry of a location, offered for removal. |
| item kind | Why an item is offered: `leftover`, `cache`, `log`, `xcode` or `installer`. |
| leftover | Data of an app that is no longer installed. |
| location | A directory below the home directory that is searched. |
| stale | Not modified for longer than the age limit. |
| survey | The size and the last modification of one file or directory tree. |
| vendor | The first two labels of a bundle id, in lower case: `com.example`. |

## `hx dedup`

| Term | Meaning |
|------|---------|
| duplicate | A file whose content exists below an originals directory, or in another file of the single directory. |
| hash cache | The file that remembers hashes between runs. |
| match | A duplicate and the original it matches. |
| mode | What happens to a duplicate: `delete`, `symlink` or `hardlink`. |
| original | The file that is kept. |
| scanned file | A regular file that a walk found. |
| single directory | The DIR of `hx dedup <DIR>`, whose files are compared with each other. |
| walk | Listing the regular files below one directory. |

## `hx pull`

| Term | Meaning |
|------|---------|
| fast-forward | Moving a branch to its upstream when it has no commits of its own. |
| pull step | What git was doing when a repository failed: reading, fetching or fast-forwarding. |
| repository | A directory with a `.git` entry. |
| upstream | The remote branch that a branch follows. |

## `hx clone`

| Term | Meaning |
|------|---------|
| forge | A service that hosts git repositories: GitHub or GitLab. |
| login | The account of the user that `gh` or `glab` knows at a host. |
| profile | A user or organization on a forge, and the link to it. |
| remote repository | A repository on a forge, before it is cloned. |
| token | The secret that shows a forge who is asking. |

## `hx copy` and `hx move`

| Term | Meaning |
|------|---------|
| action | Copy or move. |
| counter | The number in a name that was taken: `-1` in `IMG_0001-1.jpg`. |
| date source | Where the date of a file comes from: its metadata, its name or its modification time. |
| destination | DST, the last path on the command line. |
| format | What `--format-dir` or `--format-filename` says: text and tokens. |
| item | One file, symlink or whole directory, and its target. |
| plan | Every item of a run, before anything is changed. |
| source | SRC, a path to copy or move; also the path of one item. |
| target | The path an item gets. |
| token | A part of a format that stands for something else, such as `%YYYY`. |
| transfer | Copying or moving. |

## `hx disk-info`

"Disk info" is the name of the command. In code, the words below are used.

| Term | Meaning |
|------|---------|
| activity | What a drive has read and written since the system started. |
| address | How `smartctl` reaches a drive: a device and, where needed, a protocol. |
| array | What a RAID controller, or the md driver of Linux, makes of several drives. |
| attribute | A numbered value that an ATA drive reports about itself. |
| container | The part of a drive that APFS volumes share. |
| controller | A RAID controller, known by its number in the system. |
| drive | A layer with nothing below it: usually the hardware, or a virtual one. |
| finding | One reason for a verdict, or something that is only good to know. |
| inspection | What the part that may need root has found out. |
| layer | A block device, seen as part of a stack: a drive, a partition, a volume. |
| medium | What a drive stores data on: `hdd`, `ssd`, `sd_card` or `flash`, which is removable memory on USB. It can be unknown. |
| needed drive | A drive whose failure alone loses the data of a layer. |
| physical drive | A drive behind a RAID controller. The system does not see it, so it is no layer. |
| selected layer | The device the user named. |
| self-test | A test that runs inside a drive: short or extended. |
| SMART | What a drive reports about its health. |
| speed test | Reads at places spread over a device, to measure how fast it is. |
| surface test | Reading every byte of a device. |
| test level | `lite` or `full`. |
| verdict | `good`, `attention`, `failing` or `unknown`. |
| wear | How much of its rated endurance an SSD has used. |

## `hx shuttle`

| Term | Meaning |
|------|---------|
| carry | To move the bytes of a connection through the tunnel. |
| destination | The server as the user typed it: `[user@]host[:port]`. |
| fast path | QUIC straight to the server helper, next to the ssh connection. |
| filter | The rules of the lock in the packet filter of the system, pf or nftables. |
| flow | One TCP connection of a program, ended on this machine. |
| health | What the watchdog says about the link: good, degraded or dead. |
| journal | The state file of the root helper, and the lock file next to it. |
| latency | The round-trip time of a ping. |
| link | One ssh connection to the server helper, with everything in it. |
| local network | A private network this machine is connected to and that the policy opens. |
| lock | The filter, the routes and the DNS settings that force traffic into the tunnel. |
| lock state | What the root helper changed, as recorded in the journal. |
| lookup | A DNS query and what came of it. |
| mux | Many streams over one connection: yamux inside ssh, or QUIC. |
| notice | A message from the root helper to hx. |
| openings | The addresses the filter lets through. |
| outage | The time between a dead link and the next one. |
| ping | A number sent every second and echoed by the server helper. |
| policy | What the user allows to leave the machine. |
| program | Any software on this machine whose traffic is captured. |
| request | A message from hx to the root helper. |
| resolver | The address that answers DNS queries. |
| root helper | `hx __shuttle-root`, the process that runs as root on this machine. |
| server | The machine at the other end of ssh, and its pinned address. |
| server helper | `hx __shuttle-server`, the process on the server. |
| session | From the first link to the end of the run. |
| stack | The TCP/IP implementation in hx that ends each flow. |
| stream | One connection or query inside a mux. |
| target | Where a stream leads. |
| transport | The way a stream takes: ssh or QUIC. |
| TUN device | The network interface that captures the traffic; `tun` is its name. |
| tunnel | Everything between the TUN device and the server helper. |
| watchdog | What decides from silence that the link is dead. |
