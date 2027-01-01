<div align="center">

<h1>hx</h1>

<p>
<strong>Hyper eXperience</strong>: get your disk space back without losing sleep.<br>
Clear out build artifacts, leftovers of uninstalled macOS apps and duplicate files.<br>
hx always shows you the list before it touches anything.<br>
It can also sort your photos by date, clone and pull all your git repositories<br>
at once, tell you how your disk is doing, and send all your traffic through an SSH server, and nothing past it.
</p>

[![Release](https://img.shields.io/github/v/release/hxmn/hx?sort=semver&display_name=tag)](https://github.com/hxmn/hx/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)
![Platforms: Linux and macOS](https://img.shields.io/badge/platform-Linux%20%7C%20macOS-lightgrey)
![Rust 2024 edition](https://img.shields.io/badge/rust-2024%20edition-orange?logo=rust)
![unsafe forbidden](https://img.shields.io/badge/unsafe-forbidden-success)

[Install](#install) ·
[Commands](#commands) ·
[Safety](#safety-first) ·
[Scripts and AI agents](#scripts-and-ai-agents) ·
[Configuration](#configuration) ·
[Contributing](#contributing)

<br>

<img src="docs/assets/hx-clean.svg" width="760" alt="A terminal running hx clean ~/sources: a table of three build directories with size, age and project, the question to delete all of them, the answer y, and the line Deleted 3 directories (17.4 GiB).">

</div>

## Commands

| Command | What it does | Try it |
|---------|--------------|--------|
| [`hx clean`](#hx-clean) | `target`, `node_modules`, `.venv`, `build` and other directories that tools regenerate: 19 built-in rules across 16 ecosystems. With `--zero-bytes`, files that a faulty drive left with only zeros | `hx clean ~/sources --dry-run` |
| [`hx mac-clean`](#hx-mac-clean) | Leftovers of apps you uninstalled, plus stale caches, logs, Xcode build data and old installers in your macOS home directory | `hx mac-clean --dry-run` |
| [`hx dedup`](#hx-dedup) | Files whose content already exists in another directory, or twice in the same one: deleted, or replaced with links to the original | `hx dedup --duplicates ~/import --originals ~/Pictures --dry-run` |
| [`hx copy`, `hx move`](#hx-copy-and-hx-move) | Like `cp` and `mv`, but sorts and renames photos, videos and other files by date, and never overwrites | `hx copy --format-dir "%YYYY/%YYYY-%MM" ~/MyPhotos ~/SortedPhotos --dry-run` |
| [`hx pull`](#hx-pull) | Fetches every git repository below a directory and fast-forwards its current branch | `hx pull ~/sources --fetch-only` |
| [`hx clone`](#hx-clone) | Clones every repository of a GitHub or GitLab profile, except those you already have | `hx clone https://github.com/octocat` |
| [`hx disk-info`](#hx-disk-info) | Shows everything about a disk, from the file system down to the health of the drive | `hx disk-info /dev/nvme0n1` |
| [`hx shuttle`](#hx-shuttle) | Sends all TCP and DNS through an SSH server and blocks every other way out | `hx shuttle me@vps.example.com --dry-run` |

## Why hx

- 👀 **You see everything first.** Every command that deletes prints a table with sizes
  and ages, then asks: `[y]es` deletes all, `[e]dit` opens a checklist where
  you untick rows, Enter cancels.
- 🛡️ **Careful by design.** Each command proves a match before offering it:
  marker files, git status, bundle identifiers, byte-for-byte comparison.
  Symlinks are never followed.
- 🤖 **Made for scripts and AI agents.** `--dry-run`, `--yes` and `--json` on
  every destructive command, stable exit codes, and `hx --agents-help`, a
  reference written for agents.
- ⚡ **Fast.** Directories are measured in parallel, and `hx dedup` hashes
  with BLAKE3 and caches the results between runs.
- 🦀 **One small binary.** Written in Rust with `unsafe` forbidden. No
  runtime and no daemon.

## Install

**Homebrew** (macOS and Linux), with shell completions:

```bash
brew install hxmn/tap/hx
```

**Prebuilt binaries.** Download the archive for your system from the
[releases page](https://github.com/hxmn/hx/releases), check it against
`SHA256SUMS` (or its own `.sha256` file), unpack it and put `hx` on your `PATH`.

| System | Archive |
|--------|---------|
| Linux x86_64, static (any distribution) | `hx-v<version>-x86_64-unknown-linux-musl.tar.gz` |
| Linux aarch64, static (any distribution) | `hx-v<version>-aarch64-unknown-linux-musl.tar.gz` |
| Linux x86_64 (glibc 2.35+) | `hx-v<version>-x86_64-unknown-linux-gnu.tar.gz` |
| Linux aarch64 (glibc 2.35+) | `hx-v<version>-aarch64-unknown-linux-gnu.tar.gz` |
| macOS Apple silicon | `hx-v<version>-aarch64-apple-darwin.tar.gz` |
| macOS Intel | `hx-v<version>-x86_64-apple-darwin.tar.gz` |

> [!NOTE]
> 0.5.0 has archives for Linux only. On a Mac, build it from source; Homebrew
> still installs 0.4.0.

**From source**, with [rustup](https://rustup.rs) and [uv](https://docs.astral.sh/uv/):

```bash
git clone https://github.com/hxmn/hx.git && cd hx
make install    # hx in ~/.cargo/bin and completions in ~/.local/share
```

Without uv, `cargo install --locked --path crates/hx` installs hx alone.

**Shell completions.** `hx completion <shell>` prints the script for bash,
zsh, fish, elvish or PowerShell, for example:

```bash
hx completion fish > ~/.config/fish/completions/hx.fish
```

> [!NOTE]
> The Helix editor also installs a binary named `hx`. If you use Helix, put
> one of them first on your `PATH`, or install this one under another name.

## Safety first

This is about the commands that delete; [`hx copy` and `hx move`](#hx-copy-and-hx-move), [`hx pull`](#hx-pull),
[`hx clone`](#hx-clone), [`hx disk-info`](#hx-disk-info) and [`hx shuttle`](#hx-shuttle) have their own sections.

hx deletes for good: there is no trash and no undo. It makes up for that by
being picky about what it offers:

- **Nothing happens without your answer** unless you pass `--yes`. The
  default answer is no. Outside a terminal, hx refuses to guess: it exits
  with code 2 unless you pass `--dry-run` or `--yes`.
- **`--dry-run` lists and changes nothing.** Run it first.
- **Symlinks are never followed**, by any command.
- **Every path is checked again right before it is changed**, so a symlink
  put in its place after the scan is never followed.
- **Every rule leans towards keeping things.** A missed file costs some disk
  space; a wrong deletion costs data. The rules for each command are below,
  and in full in `hx <command> --agents-help`.

## `hx clean`

Finds directories that tools can regenerate, shows each one's size and how
long ago its project was last changed, and deletes the ones you confirm.

```bash
hx clean                             # scan the current directory, then ask
hx clean ~/sources --older-than 90d  # only projects untouched for 90 days
hx clean ~/sources --dry-run         # list only, delete nothing
hx clean --hidden                    # also search inside hidden directories
hx clean --zero-bytes /mnt/storage   # files with only zero bytes instead
```

Ages are a whole number and a unit: `d` days, `w` weeks, `m` months
(30 days) or `y` years.

**How it decides.** A directory is offered only when a marker file confirms
what it is (`Cargo.toml` next to `target`, `pyvenv.cfg` inside `.venv`) and
git tracks no file inside it. Hidden directories are skipped unless you pass
`--hidden`. The built-in rules cover Rust, Java, JavaScript, Python, Go, PHP,
Zig, C/C++, .NET, Swift, Elixir, Haskell, Terraform, Dart, OCaml and direnv;
`hx clean --agents-help` lists them, and the config file can turn them off
or add your own.

**Files with only zero bytes.** A faulty drive can leave files that have a name
and a size, but only zeros inside. `hx clean --zero-bytes` finds them, adds up
their sizes and deletes the ones you confirm. Empty files and files that git
tracks are left out. Look through the list first: unfinished downloads and new
disk images can have only zeros too, and a damaged file may have a good copy in
a backup.

## `hx mac-clean`

Looks through your macOS home directory for leftovers of apps that are no
longer installed, and for caches, logs, Xcode build output and installers
that nothing has changed for a month.

```console
$ hx mac-clean
      SIZE  KIND       MODIFIED      PATH
   8.2 GiB  xcode      5 months ago  ~/Library/Developer/Xcode/DerivedData/Shop-bxkqzt
   1.3 GiB  leftover   1 year ago    ~/Library/Application Support/com.example.Editor
 612.0 MiB  cache      3 months ago  ~/Library/Caches/Homebrew
 148.3 MiB  installer  8 months ago  ~/Downloads/Editor-2.1.dmg
   4.0 KiB  leftover   1 year ago    ~/Library/Preferences/com.example.Editor.plist

Found 5 items (10.2 GiB).
Delete all 5 items (10.2 GiB)? [y]es / [e]dit selection / [N]o:
```

```bash
hx mac-clean --dry-run               # list only, delete nothing
hx mac-clean --kind cache,xcode      # only some kinds
hx mac-clean --older-than 0d         # also what changed recently
hx mac-clean --min-size 100M         # only the big caches, logs and builds
```

| Kind | What it is |
|------|------------|
| `leftover` | Preferences, saved state, containers, support files, caches and logs named after the bundle identifier of an app that is no longer installed |
| `cache` | Entries of `~/Library/Caches` |
| `log` | Entries of `~/Library/Logs` |
| `xcode` | Entries of Xcode's `DerivedData`, device support and simulator cache directories |
| `installer` | `.dmg` and `.pkg` files in `~/Downloads` |

> [!WARNING]
> Caches, logs and Xcode files come back when their tools need them.
> Leftovers do not, and they are found by a rule of thumb: read the list
> before you confirm. `hx mac-clean --kind cache,log,xcode,installer` leaves
> leftovers out.

<details>
<summary><strong>How leftovers are found</strong></summary>

- An app counts as uninstalled when no app in `/Applications` or
  `~/Applications` shares the first two labels of its bundle identifier
  (`com.example`). One installed app of a vendor protects everything of that
  vendor.
- Its files are offered only when a preferences file, saved state or
  container proves the identifier belonged to an app, and none of the
  vendor's files has changed for 30 days (`--older-than`).
- An app you keep somewhere else and have not opened for a month looks
  uninstalled. Add its folder to `app_dirs`, or its identifier to `ignore`,
  in the config file.
- Files of macOS itself (`com.apple.*`) are never offered.

</details>

<details>
<summary><strong>Full Disk Access, and running off macOS</strong></summary>

macOS limits what a terminal may read and delete in `~/Library`. If
`hx mac-clean` warns that items could not be read, or fails to delete some,
give your terminal Full Disk Access in System Settings > Privacy & Security.

On other systems the command needs `--home <DIR>` and `--apps <DIR>`, which
point it at a macOS home directory and app directory mounted from elsewhere.

</details>

## `hx dedup`

Compares two directories by content. Every file in the duplicates directory
whose exact bytes also exist somewhere in the originals directory, under any
name, is listed with its original. Then it is deleted, or replaced with a
link to the original. Run it without arguments and it asks for both
directories. Give it one directory, `hx dedup ~/Photos`, and it finds the
duplicates inside that one.

```console
$ hx dedup
? Directory with duplicates: ~/Downloads/phone-export
? Directory with originals: ~/Pictures/library
      SIZE  DUPLICATE                               ORIGINAL
   4.1 MiB  ~/Downloads/phone-export/IMG_0012.jpg   ~/Pictures/library/2026/06/IMG_0012.jpg
   3.8 MiB  ~/Downloads/phone-export/IMG_0013.jpg   ~/Pictures/library/2026/06/IMG_0013.jpg
  12.0 MiB  ~/Downloads/phone-export/clip copy.mov  ~/Pictures/library/2026/06/clip.mov

Found 3 duplicates (19.9 MiB).
Delete all 3 files (19.9 MiB)? [y]es / [e]dit selection / [N]o:
```

```bash
hx dedup ~/Photos                                                 # duplicates inside one directory
hx dedup --duplicates ~/import --originals ~/Pictures --dry-run   # list only
hx dedup --duplicates ~/backup --originals ~/work --mode hardlink # link instead of delete
hx dedup --duplicates ~/dl --originals ~/a --originals ~/b        # several originals
```

| `--mode` | What happens to a duplicate |
|----------|-----------------------------|
| `delete` (default) | It is deleted, and directories this leaves empty are removed too. |
| `symlink` | It becomes a symbolic link to its original. |
| `hardlink` | It becomes a hard link to its original (same file system only). |

**One directory.** Of the files with the same content, the one with the
shortest path stays, then the oldest one: `photo.jpg` wins over
`photo copy.jpg` and `backup/photo.jpg`. Identical files can be there on
purpose, for example in source trees and app bundles, so read the list first.

**How it decides.** Originals are never changed. With `--duplicates` and
`--originals`, the directories may not contain each other. Right before a duplicate is deleted or replaced, it
is compared with its original byte for byte, so a file that changed in the
meantime is left alone. Empty files are skipped; `--min-size` skips more, and
`--hidden` includes dot-files.

**Hash cache.** Hashes are kept in `~/.cache/hx/dedup-hashes.json` (or under
`$XDG_CACHE_HOME`), so a second run over the same directories, such as
`--dry-run` followed by `--yes`, reads only what changed. The cache is safe
to delete.

## `hx copy` and `hx move`

Work like `cp -r` and `mv`, with two differences: they can build new
directories and names from the date of each file, and they never overwrite
anything.

```console
$ hx copy --format-dir "%YYYY/%YYYY-%MM" ~/MyPhotos ~/SortedPhotos
Copied 1204 files (5.1 GiB); 3 skipped (already there).
note: 12 files without a date in the metadata or the name; used the modification time
```

```bash
hx copy --format-dir "%YYYY/%YYYY-%MM" ~/MyPhotos ~/Sorted --dry-run   # show where everything would go
hx copy --format-filename "%YYYY-%MM-%DD_%name" ~/MyPhotos ~/Renamed   # new names, same directories
hx move --format-dir "%YYYY" ~/Photos ~/Photos                         # sort a directory in place
hx move ~/Downloads/album ~/Music                                      # like mv
```

| Token | Value |
|-------|-------|
| `%YYYY` `%YY` `%MM` `%DD` | Year, year with two digits, month, day |
| `%HH` `%mm` `%ss` | Hour, minute, second |
| `%name` `%ext` | The file name without its extension, and the extension |
| `%%` | A percent sign |

**The date** is when a photo or video was taken, read from JPEG, HEIC, TIFF,
PNG, WebP, several RAW formats, MP4, MOV and MKV. A file without that uses a
date in its name (`IMG_20240315_142530.jpg`), else its modification time.

**Nothing is lost.** A taken name gets a counter, `IMG_1-1.jpg`. A file that is
already there with the same content is skipped, so you can repeat a run;
`hx move` leaves such a file where it is. Between disks, a file is deleted only
after its copy is safely written.

Neither command asks before it starts, like `cp` and `mv`. With a format,
hidden files need `--hidden` and symlinks are left out; without one,
everything is included.

## `hx pull`

Goes to every git repository below the current directory, fetches it, and
fast-forwards the branch that is checked out.

```console
$ hx pull
STATUS    BRANCH  DETAILS            REPOSITORY
updated   main    3 commits          api
diverged  topic   2 ahead, 5 behind  web
skipped   -       detached HEAD      tools/linter

14 repositories: 1 updated, 11 up to date, 1 diverged, 1 skipped.
```

```bash
hx pull ~/sources       # search another directory
hx pull --fetch-only    # fetch, then list what could be pulled
hx pull --hidden        # also search inside hidden directories
```

**What it leaves alone.** hx never merges, rebases or stashes. A branch that
has diverged from its upstream is listed for you to sort out. Uncommitted
changes stay; if they are in the way, git refuses and that repository does
not change. Submodules are left to the repository around them.

**No questions.** Eight repositories are worked on at once, so git and ssh
cannot ask for a password or an unknown host key; such a repository is
listed as failed. ssh agents and credential helpers work as usual.

The exit code is 1 when a repository failed or has diverged; the others are
pulled anyway. The search does not go on inside a repository, unless it is the
directory you start from.

## `hx clone`

Takes the link to a profile on GitHub or GitLab and clones all its
repositories, eight at a time. What is already there is skipped and not
changed, so run it again to get what is new.

```console
$ hx clone https://github.com/octocat
STATUS  REPOSITORY
cloned  Hello-World
cloned  Spoon-Knife

8 repositories: 2 cloned, 6 skipped (already there).
```

```bash
hx clone https://gitlab.com/octocat ~/code    # into another directory
hx clone https://git.example.com/octocat      # from your own GitLab server
hx clone https://github.com/octocat --ssh     # with your ssh key
```

**Which repositories.** All that the profile owns, forks and archived ones
included. GitHub organizations work too, GitLab groups do not.

**Private repositories** are cloned too if you have logged in with
[`gh`](https://cli.github.com) or [`glab`](https://docs.gitlab.com/cli/):

```bash
gh auth login                                      # once, for GitHub
glab auth login --hostname git.example.com         # once, for a GitLab server
```

hx sets `gh` or `glab` as the credential helper of each private clone, so that
`hx pull` works there later. Without them, a token in `GH_TOKEN`,
`GITHUB_TOKEN` or `GITLAB_TOKEN` finds private repositories, and git needs
`--ssh` or a credential helper of yours to clone them. `GITLAB_TOKEN` is sent
only to `gitlab.com` or the host in `GITLAB_HOST`.

As with `hx pull`, git cannot ask for a password here. A repository that fails
is listed with git's message, the others are cloned anyway, and the exit code
is 1. hx needs `curl` to ask for the list.

## `hx disk-info`

Takes any disk, partition or volume and shows what is below it, what is on
it, how full it is, and whether the drive at the bottom is healthy. `hx di` is short for it, and
without a device it lists your drives and asks for one.

```console
$ hx disk-info /dev/mapper/my--vg-root

  my--vg-root                                                 ▲ NEEDS ATTENTION
  logical volume · 1.8 TiB · ext4 · mounted at /

  ▲ nvme0n1: data that could not be read or written correctly: 7 times

  Layers ──────────────────────────────────────────────────────────────────────
  nvme0n1                       drive              1.8 TiB  Samsung SSD 990 PRO 2TB
  └─ nvme0n1p3                  partition          1.8 TiB  crypto_LUKS
     └─ nvme0n1p3_crypt         encrypted          1.8 TiB  LUKS2  LVM2_member
        └─ my--vg-root ◀        logical volume     1.8 TiB  ext4  /

  Space ───────────────────────────────────────────────────────────────────────
  /                ███████████████░░░░░░░░░   64%  620.4 GiB free of 1.8 TiB

  Health of nvme0n1 ───────────────────────────────────────────────────────────
  Self-assessment  ✔ the drive calls itself healthy
  Temperature      ████████████░░░░░░░░░░░░  41 °C, the limit is 82 °C
  Wear             █░░░░░░░░░░░░░░░░░░░░░░░    4%  of its rated endurance is used
  Spare blocks     ████████████████████████  100%  are left, the limit is 10%
  Has run for      533 days (12798 hours), power cycles: 25
  Written          30.5 TiB
  Media errors     7
```

There is more than fits here: ids and mount options, the connection and
firmware of the drive, all SMART attributes of a SATA drive, and its latest
self-tests.

```bash
hx di                                      # choose one of your drives
hx disk-info /dev/sda                      # a whole drive, HDD or SSD
hx disk-info /dev/disk3s1                  # a volume on macOS
hx disk-info /dev/sda --no-sudo            # only what you may see without root
hx disk-info /dev/sda --allow-lite-test    # about 3 minutes
hx disk-info /dev/sda --allow-full-test    # hours, up to a day on a large HDD
hx disk-info /dev/sda --json               # one JSON report, for scripts
hx disk-info /dev/sda --no-color           # monochrome, also with NO_COLOR
```

**Health** is read with `smartctl`: install the package `smartmontools`.
Without it hx shows the rest. Do not trust the drive's own word alone: many
drives with unreadable sectors still call themselves healthy, so hx also
looks at bad sectors, wear, temperature, failed self-tests, file system
errors and degraded arrays, and names each reason. SD cards and most USB
sticks have no health data; only `--allow-full-test`, which reads all of them,
finds their errors.

**Root.** Drives tell only root about their health. hx asks for `sudo` when
something needs it, and runs only that part as root. In a script, where nobody
can type the password, it shows what it can and warns that the rest is missing.

**Tests only read**, so they are safe while the disk is in use, though it is
slower meanwhile. The lite test measures the read speed across the disk and
runs the drive's short self-test. The full test runs the extended one, or
reads every byte if the drive has none. A drive that does not answer for 3
minutes is given up and called failing. After Ctrl-C a self-test goes on
inside the drive; `sudo smartctl -X <DEVICE>` stops it.

**RAID controllers.** The system sees only the array that the controller makes,
so on Linux hx asks the drives behind MegaRAID controllers (also sold as Dell
PERC, Avago and Broadcom) themselves. It cannot tell which of them an array is
on, or whether one is missing: the software of the controller, such as
`storcli`, can. hx does not look behind other controllers.

## `hx shuttle`

Sends all TCP connections and DNS queries of this computer through an SSH
server you can log in to, like `sshuttle`. Unlike a plain tunnel, it also
closes every other way out for as long as it runs. If the connection dies,
there is no internet until it is back.

```console
$ hx shuttle me@vps.example.com
 vps.example.com   UP via QUIC   00:42:10                 local networks are blocked
 latency   ssh 31 ms   QUIC 24 ms  loss 0%
   50│
     │      ⢀⡀                    ⡠⢄
     │⣀⣀⣀⣀⡠⠔⠁⠈⠢⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⡠⠊  ⠑⠤⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀⣀
   25│
     │
    0│
     └──────────────────────────────────────────────────────────────────────────────
    -5m                                                                          now
 down 3.1 MiB/s  total 1.2 GiB   up 210.0 KiB/s  total 88.0 MiB
 connections 37   dns 1204   rejected udp 310  icmp 4

 00:00:02 up: only the tunnel is open; local networks are blocked
 q quit   r reconnect, ssh may ask   d details
```

`d` keeps the graph and shows what is behind the numbers: every connection,
the busiest first, and the latest DNS lookups.

```console
 connections, 3 of 37         via  time        rate         down       up
 downloads.example.com:443    QUIC 00:01:15    2.9 MiB/s    210.4 MiB  1.1 MiB
 chat.example.com:443         QUIC 00:41:52    310 B/s      4.2 MiB    1.9 MiB
 192.0.2.7:8443               QUIC refused     0 B/s        0 B        0 B

          DNS lookups              type   took     answer
 00:42:08 chat.example.com         A      26 ms    192.0.2.80
 00:42:01 chat.example.com         AAAA   25 ms    no records
```

```bash
hx shuttle me@vps.example.com --dry-run      # print the rules and routes, change nothing
hx shuttle me@vps.example.com --lan          # leave printers, NAS and the like reachable
hx shuttle me@vps.example.com --restore      # give the network back when the connection dies
hx shuttle me@vps.example.com --no-tui       # lines instead of the graph
hx shuttle --unlock                          # undo what a crashed run left behind
```

Nothing has to be installed on the server, and root is not needed there: hx
places a copy of itself in `~/.cache/hx/shuttle`. On this computer it asks
for `sudo`, for a small helper that changes the packet filter, the routes
and the DNS settings, and puts them back at the end. Linux needs `nft` and
`ip`.

**Faster with QUIC.** Where the server can be reached over UDP, hx also
connects to it with QUIC, and new connections use that as long as it is not
slower. It helps most when packets get lost: connections no longer wait for
each other. Each side accepts only the certificate it was told about through
ssh, and keys are exchanged in a way that also holds against quantum
computers. The server picks a free UDP port from 60001 to 60010, so open
these in its firewall, or name one with `--udp-port`. Without it, everything
goes through ssh.

**What may leave this computer** while it runs, enforced by the packet
filter (`pf` on macOS, `nftables` on Linux):

- TCP to the address and port of your SSH server;
- UDP to one port of your SSH server, for QUIC, once both sides have agreed
  on it;
- traffic to local networks you allowed with `--lan` or `--exclude`, which
  can only be private address ranges, and never DNS;
- DHCP, or the computer would lose its address.

So the UDP of other programs, `ping`, IPv6 and mDNS do not work. Programs notice at once and
fall back to TCP over IPv4 where they can. Video calls, AirDrop and finding
printers may not.

**What it does not protect from:**

- Traffic before it is up and after it has stopped.
- Programs running as root. They can go around a packet filter or change it.
- Another program that removes the filter: hx puts it back, but up to 5
  seconds can pass.
- Virtual machines bridged to a network adapter. Those behind NAT are
  covered.
- Your SSH server sees what any provider sees. The local network sees the
  server's address and how much you send.
- Anything that can replace your `hx` binary can wait for the next `sudo`,
  as with any program you start with `sudo`.

> [!IMPORTANT]
> The leak tests (`make test-net`) have been run on Debian and Ubuntu. They
> have not been run on macOS yet.

If hx crashes, the computer stays offline on purpose. The same command
resumes, `hx shuttle --unlock` opens the network, and a reboot does too.
`hx shuttle --agents-help` has every detail.

## Scripts and AI agents

Every destructive command works the same way without a person at the
keyboard:

| You want to | Pass |
|-------------|------|
| See what would happen | `--dry-run` |
| Do it without a question | `--yes` |
| Read the result from a program | `--json` (with `--dry-run` or `--yes`): exactly one JSON object on stdout |

Results go to stdout; progress, notes and warnings go to stderr.

| Exit code | Meaning |
|-----------|---------|
| `0` | Success, including "nothing to do", a dry run and a "no" answer |
| `1` | Runtime failure: I/O error, invalid config file, or an operation failed |
| `2` | Invalid invocation, or `--dry-run`/`--yes` missing outside a terminal |
| `130` | Interrupted with Ctrl-C |

`hx --agents-help` prints a Markdown reference written for AI agents: every
flag, every rule, the JSON schemas and a safe workflow.
`hx <command> --agents-help` prints just that command's part.

<details>
<summary><strong>Other flags</strong></summary>

| Flag | Prints |
|------|--------|
| `hx --help` | Help for people. |
| `hx --agents-help` | The reference for AI agents, as Markdown. |
| `hx --version` | The version. |
| `hx --changelog` | What changed in this version. |
| `hx --full-changelog` | The whole changelog. |

</details>

## Configuration

Optional. hx reads `$XDG_CONFIG_HOME/hx/config.toml`, else
`~/.config/hx/config.toml`, or the file given with `--config` or `HX_CONFIG`.

```toml
[clean]
disable = ["dotnet", "go"]                   # built-in rules to turn off

[[clean.rules]]                              # your own rules, checked first
name = "my-cache"
dirs = [".my-cache"]
markers = ["my-tool.toml"]                   # next to the directory: exact name or *suffix
inner_markers = []                           # directly inside the directory: exact name

[mac-clean]
disable = ["installer"]                      # kinds that are not searched
ignore = ["com.example.tool", "Homebrew"]    # entry names that are never listed
app_dirs = ["/Volumes/Data/Applications"]    # more directories with installed apps

[shuttle]
host = "me@vps.example.com"                  # used when no host is given
lan = false                                  # like --lan
exclude = ["192.168.1.0/24"]                 # joined with --exclude
dead_after = "15s"                           # silence that counts as dead
```

Unknown keys are errors, so a typo never silently turns a safeguard off.

## Contributing

```bash
make            # list every target
make setup      # install what development needs, given rustup and uv
make build      # debug build
make check      # format, lints, docs and tests: the gate for every commit
make test-net   # leak tests of hx shuttle, in Linux VMs with Lima
```

The checks run locally only, and so do release builds (`make dist`). Commits
follow [Conventional Commits](https://www.conventionalcommits.org/), one
logical change each. [`AGENTS.md`](AGENTS.md) has the conventions for people
and coding agents alike, design decisions are recorded in
[`docs/adrs/`](docs/adrs/), and each command's plan is in
[`docs/plans/`](docs/plans/). Open tasks are in
[`docs/backlog/`](docs/backlog/).

## License

hx is licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in hx by you, as defined in the Apache-2.0 license,
shall be dual licensed as above, without any additional terms or conditions.
