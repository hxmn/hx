# Changelog

All notable changes to hx are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and hx uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- `hx clean --zero-bytes` finds files that are not empty but have only zero
  bytes, as a faulty drive leaves them, lists them with their sizes and deletes
  the ones you confirm. Files that git tracks are kept, and every file is read
  once more right before it is deleted.
- `hx dedup <DIR>` removes duplicates inside one directory. Of the files with
  the same content, the one with the shortest path stays, then the oldest one.
  The others are deleted or, with `--mode`, replaced with links to it.

## [0.5.0] - 2027-01-01

### Added

- `hx pull` finds the git repositories below the current directory, fetches
  them and fast-forwards their current branches, eight at a time. It never
  merges, rebases or stashes: diverged branches are listed and left alone.
  `--fetch-only` only shows what could be pulled, and `--json` prints a
  report.
- `hx clone <LINK>` clones every repository of a GitHub or GitLab profile into
  the current directory or another one, eight at a time, and skips those that
  are already there. It works with your own GitLab server. Private
  repositories are found and cloned with your login in `gh` or `glab`, or found
  with a token in `GH_TOKEN`, `GITHUB_TOKEN` or `GITLAB_TOKEN`. `--ssh` clones
  over SSH, and `--json` prints a report.
- `hx copy` and `hx move` work like `cp -r` and `mv`, but never overwrite a
  file: a taken name gets a counter (`IMG_1-1.jpg`), and a file that is there
  already with the same content is skipped. `--format-dir "%YYYY/%YYYY-%MM"`
  sorts photos and videos into directories by the date they were taken, and
  `--format-filename` renames them. Files without that date use the one in
  their name, else their modification time. `--dry-run` shows where everything
  would go, and `--json` prints a report.
- `hx disk-info <DEVICE>` shows everything about a disk on Linux and macOS: the
  layers from the drive to the file system, free space, the drive, and its
  health with the reasons for the verdict. It warns about a volume that is lost
  when one of its drives fails, and asks the drives behind a MegaRAID controller
  one by one. SD cards and most USB sticks have no health data, and it says how
  to check them instead. It becomes root with sudo by itself;
  `--no-sudo` shows what you may see without. `hx di` is short for it, and
  without a device it lists the drives and asks for one.
- `hx disk-info --allow-lite-test` measures the read speed and runs the short
  self-test of the drive, `--allow-full-test` the extended one. Tests only
  read, and give up on a drive that stops answering. `--no-color` prints without colors, `--json` prints a report.
- `hx shuttle [USER@]HOST` sends all TCP and DNS of the computer through an
  SSH server and blocks every other way out while it runs. If the connection
  dies, the computer stays offline and hx reconnects. Its leak tests have not
  been run on macOS yet: do not rely on it there.
- `--lan` and `--exclude <CIDR>` leave connected private networks reachable,
  `--exec <CMD>` runs a command when the connection dies, and `--restore`
  gives the network back instead of staying offline.
- In a terminal, `hx shuttle` shows a screen with a graph of the latency,
  traffic, connections and events. `q` quits, `r` connects again and lets ssh
  ask for a password. `d` shows each connection, with its name, state, rate
  and traffic, and the latest DNS lookups with their answers. `--no-tui`
  prints lines instead.
- Where the server can be reached over UDP, new connections use QUIC next to
  ssh, which is faster, above all when packets get lost. hx falls back to ssh
  by itself. `--udp-port <PORT>` names the port, and `--transport ssh` turns
  QUIC off.
- `hx shuttle --unlock` undoes what a crashed run left behind, and
  `--dry-run` prints the packet filter rules, routes and DNS changes.
- `make install` also installs completions for bash, zsh and fish.

### Fixed

- An error of the operating system is printed once, not twice.
- `hx completion --agents-help` prints the reference instead of asking for the
  shell.

## [0.4.0] - 2026-12-01

### Added

- `hx completion <SHELL>` prints a completion script for bash, zsh, fish,
  elvish or PowerShell.
- Releases have static Linux builds (`x86_64-unknown-linux-musl` and
  `aarch64-unknown-linux-musl`) that run on any distribution, and a
  `.sha256` file next to each archive.

### Changed

- Release archives are named after the tag: `hx-v<version>-<target>.tar.gz`.

## [0.3.1] - 2026-12-01

### Added

- hx is licensed under MIT OR Apache-2.0.
- Each GitHub release has prebuilt archives of hx for Linux and macOS
  (x86_64 and aarch64) with SHA-256 checksums.

## [0.3.0] - 2026-12-01

### Added

- `hx dedup --duplicates <DIR> --originals <DIR>` finds every file below the
  duplicates directory whose content also exists somewhere below the
  originals directory, whatever its name, lists each with its original, and
  deletes the ones you confirm. Directories this leaves empty are removed.
- `--mode symlink` or `--mode hardlink` replaces each duplicate with a link
  to its original instead of deleting it.
- Without `--duplicates` or `--originals`, `hx dedup` asks for the
  directories in a terminal.
- Hashes are cached in `~/.cache/hx` (or `$XDG_CACHE_HOME/hx`), so a second
  run over the same directories reads only what changed. Every file is
  compared byte for byte right before it is changed, so a stale cache can
  never cause a wrong deletion.
- `--dry-run` lists without changing anything; `--yes` acts without asking.
  `--min-size` and `--hidden` choose which files are compared.
- `hx dedup --json` prints a machine-readable report, together with
  `--dry-run` or `--yes`.

## [0.2.0] - 2026-11-30

### Added

- `hx mac-clean` looks through a macOS home directory for leftovers of apps
  that are no longer installed and for caches, logs, Xcode build output and
  installers in Downloads that nothing has modified for a while. It shows
  each one's size and age and deletes the ones you confirm.
- An app counts as uninstalled when no app in `/Applications` or
  `~/Applications` shares the first two labels of its bundle identifier.
  Its files are offered once none of them has changed for 30 days.
- Deletion is permanent, as in `hx clean`. Symlinks are never followed, and
  files of macOS itself (`com.apple.*`) are never offered.
- `--kind` limits the search to some kinds. `--older-than <AGE>` (default
  `30d`) and `--min-size <SIZE>` (default `1M`) set what is old enough and
  large enough to list.
- `--dry-run` lists without deleting; `--yes` deletes without asking.
- `--json` prints a machine-readable report, together with `--dry-run` or
  `--yes`.
- `--home <DIR>` and `--apps <DIR>` point the command at another home
  directory and other app directories. Systems other than macOS require
  them.
- A `[mac-clean]` config section can turn kinds off, name entries that are
  never listed, and add directories with installed apps.

## [0.1.0] - 2026-11-30

### Added

- `hx clean` finds directories that tools can regenerate (`target`,
  `node_modules`, `.venv`, `build` and others from 19 built-in rules across
  Rust, Java, JavaScript, Python, Go, PHP, Zig, C/C++, .NET, Swift, Elixir,
  Haskell, Terraform, Dart, OCaml and direnv), shows each one's size and how
  long ago its project was last modified, and deletes the ones you confirm.
- A directory is offered only when a marker file confirms what it is and git
  tracks no file inside it. Symlinks are never followed. Deletion is
  permanent.
- `hx clean` asks before deleting: delete everything listed, edit the
  selection in a checklist where every row starts ticked, or cancel.
- `hx clean PATH...` scans the given directories instead of the current one.
- `--older-than <AGE>` keeps only projects not modified for at least AGE
  (`30d`, `8w`, `6m`, `1y`).
- `--dry-run` lists without deleting; `--yes` deletes without asking.
- `--json` prints a machine-readable report, together with `--dry-run` or
  `--yes`.
- `--hidden` also searches inside hidden directories.
- A config file (`~/.config/hx/config.toml`, `--config` or `HX_CONFIG`) can
  turn built-in rules off and add your own.
- `hx --version`, `hx --help`, `hx --agents-help` (a reference for AI
  agents), `hx --changelog` and `hx --full-changelog`.
