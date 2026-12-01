# hx

hx (Hyper eXperience) is a command-line tool that automates routine
developer-environment tasks.

## Install

Download the archive for your system from the
[releases page](https://github.com/hxmn/hx/releases): Linux (x86_64 or
aarch64, glibc 2.35 or newer) or macOS (Intel or Apple silicon). Check it
against `SHA256SUMS`, unpack it and put `hx` on your `PATH`. Or build it
from source with a stable Rust toolchain:

```bash
make install    # cargo install --locked --path crates/hx
```

## `hx clean`

`hx clean` finds directories that tools can regenerate (`target`,
`node_modules`, `.venv`, `build` and similar), shows each one's size and how
long ago its project was last modified, and deletes the ones you confirm.

```console
$ hx clean ~/sources
      SIZE  ARTIFACT      MODIFIED      PROJECT
  12.4 GiB  target        8 months ago  ~/sources/foo
   3.1 GiB  node_modules  1 year ago    ~/sources/web-app
   1.9 GiB  .venv         2 days ago    ~/sources/ml-exp

Found 3 directories in 3 projects (17.4 GiB).
Delete all 3 directories (17.4 GiB)? [y]es / [e]dit selection / [N]o:
```

Answer `y` to delete everything listed, `e` to untick some rows in a
checklist first, or press Enter to cancel.

Common invocations:

```bash
hx clean                             # scan the current directory, then ask
hx clean ~/sources --older-than 90d  # only projects untouched for 90 days
hx clean ~/sources --dry-run         # list only, delete nothing
```

Ages take a whole number and a unit: `d` days, `w` weeks, `m` months
(30 days) or `y` years. `--yes` deletes without asking and `--json` prints a
machine-readable report; see `hx clean --help`.

### Safety

A directory is offered only when a marker file confirms what it is (for
example `Cargo.toml` next to `target`, or `pyvenv.cfg` inside `.venv`) and
git tracks no file inside it. Symlinks are never followed, and hidden
directories are not searched unless you pass `--hidden`. Deletion is
permanent: there is no trash and no undo.

### Configuration

hx reads `$XDG_CONFIG_HOME/hx/config.toml`, else `~/.config/hx/config.toml`,
or the file given with `--config` or `HX_CONFIG`.

```toml
[clean]
disable = ["dotnet", "go"]      # built-in rule names to turn off

[[clean.rules]]                 # extra rules, checked before the built-in ones
name = "my-cache"
dirs = [".my-cache"]
markers = ["my-tool.toml"]      # next to the directory; exact name or *suffix
inner_markers = []              # directly inside the directory; exact name
```

`hx --agents-help` lists the built-in rules.

## `hx mac-clean`

`hx mac-clean` looks through your macOS home directory for leftovers of apps
that are no longer installed, and for caches, logs, Xcode build output and
installers that nothing has modified for a month. It shows each one's size
and age and deletes the ones you confirm.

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

Answer `y` to delete everything listed, `e` to untick some rows in a
checklist first, or press Enter to cancel.

Common invocations:

```bash
hx mac-clean                         # scan your home directory, then ask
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

`--yes` deletes without asking and `--json` prints a machine-readable report;
see `hx mac-clean --help`.

### Safety

Deletion is permanent: there is no trash and no undo. Caches, logs and Xcode
files come back when their tools need them. Leftovers do not, and they are
found by a rule of thumb, so read the list before you confirm:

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
- Files of macOS itself (`com.apple.*`) are never offered, and symlinks are
  never followed.

To leave leftovers out altogether, run
`hx mac-clean --kind cache,log,xcode,installer`, or put
`disable = ["leftover"]` in the config file.

macOS limits what a terminal may read and delete in `~/Library`. If
`hx mac-clean` warns that items could not be read, or fails to delete some,
give your terminal Full Disk Access in System Settings > Privacy & Security.

On systems other than macOS the command needs `--home <DIR>` and
`--apps <DIR>`, which point it at a macOS home directory and app directory
mounted from elsewhere.

### Configuration

```toml
[mac-clean]
disable = ["installer"]                      # kinds that are not searched
ignore = ["com.example.tool", "Homebrew"]    # entry names that are never listed
app_dirs = ["/Volumes/Data/Applications"]    # more directories with installed apps
```

`hx mac-clean --agents-help` has the exact rules and the list of directories.

## `hx dedup`

`hx dedup` compares two directories by content. Every file in the
duplicates directory whose exact content also exists somewhere in the
originals directory, under any name, is listed with its original; then it is
deleted, or replaced with a link to the original.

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

Without arguments it asks for both directories. Common invocations:

```bash
hx dedup --duplicates ~/import --originals ~/Pictures             # list, then ask
hx dedup --duplicates ~/import --originals ~/Pictures --dry-run   # list only
hx dedup --duplicates ~/backup --originals ~/work --mode hardlink # link instead of delete
```

| `--mode` | What happens to a duplicate |
|----------|-----------------------------|
| `delete` (default) | It is deleted; directories this leaves empty are removed too. |
| `symlink` | It becomes a symbolic link to its original. |
| `hardlink` | It becomes a hard link to its original (same file system only). |

`--originals` can be given more than once. `--min-size` skips small files
(empty files are always skipped), `--hidden` includes dot-files, `--yes`
acts without asking and `--json` prints a machine-readable report; see
`hx dedup --help`.

### Safety

Originals are never changed. Symlinks are never followed. The two
directories may not contain each other. Right before a duplicate is deleted
or replaced, it is compared with its original byte for byte, so a file that
changed in the meantime is left alone. Deletion is permanent: there is no
trash and no undo.

### Hash cache

Hashes are cached in `~/.cache/hx/dedup-hashes.json` (or under
`$XDG_CACHE_HOME`), so a second run over the same directories, such as
`--dry-run` followed by `--yes`, reads only what changed. The cache is safe
to delete.

## Other flags

| Flag | Prints |
|------|--------|
| `hx --help` | Help for people. |
| `hx --agents-help` | The reference for AI agents, as Markdown. |
| `hx --version` | The version. |
| `hx --changelog` | What changed in this version. |
| `hx --full-changelog` | The whole changelog. |

## Build and test

```bash
make build      # debug build
make check      # format check, clippy and tests: run before every commit
make install    # install hx with cargo
```

`make` alone lists every target.

Design decisions are recorded in [`docs/adrs/`](docs/adrs/), and plans in
[`docs/plans/`](docs/plans/).

## License

hx is licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in hx by you, as defined in the Apache-2.0 license,
shall be dual licensed as above, without any additional terms or conditions.
