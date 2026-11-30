# ADR-0006: How `hx mac-clean` decides what to offer

- Status: Accepted
- Date: 2026-11-30

## Context

`hx mac-clean` removes things from a macOS home directory. Two groups are
worth removing: leftovers of apps that are no longer installed, and disposable
files that nothing has used for a while. Unlike the directories `hx clean`
deletes, much of this cannot be regenerated: an app's support directory can
hold the user's only copy of its data. And removal is permanent (ADR-0007).

There is no marker file to confirm a match, as there is for `target` next to
`Cargo.toml`. macOS keeps no record that ties a file in `~/Library` to the app
that wrote it, and once an app is gone nothing says what its files were
called. Whatever rule is chosen is a heuristic. A false positive costs the
user data, for good; a false negative costs some disk space. As in ADR-0004,
the design leans toward false negatives, and here it leans hard.

The implementer and the test suite run on Linux, so the rules must work on
any Unix from the file system alone, with the home directory as a parameter.

## Decision

### Kinds and items

An item is one entry (a file, or a directory with everything in it) directly
inside a known location. Every item has one kind:

| Kind | Locations, relative to the home directory |
|------|-------------------------------------------|
| `leftover` | The nine locations in the table under "Leftovers" |
| `cache` | `Library/Caches` |
| `log` | `Library/Logs` |
| `xcode` | `Library/Developer/Xcode/DerivedData`, `Library/Developer/Xcode/iOS DeviceSupport`, `Library/Developer/Xcode/watchOS DeviceSupport`, `Library/Developer/Xcode/tvOS DeviceSupport`, `Library/Developer/CoreSimulator/Caches` |
| `installer` | `Downloads`: regular files ending in `.dmg` or `.pkg`, not in subdirectories |

The last four are the stale kinds. An entry that qualifies as a leftover is
never also offered as a stale item.

### Stale items

An entry of a stale location is offered when nothing in it was modified for at
least the age limit (default 30 days) and its disk usage is at least the size
limit (default 1 MiB). The age limit keeps caches that are in use; the size
limit keeps hundreds of tiny entries out of the list.

### Leftovers

Apps name their files after their bundle identifier, a reverse-DNS string such
as `com.example.Editor`. A leftover is found through that name:

1. **Identifier.** The entry's name is an identifier, followed by the suffix
   its location uses. An identifier has three or more labels separated by
   dots; a label is ASCII letters, digits, `-` or `_`; the first label is at
   least two letters and nothing else. Names such as `Homebrew`, `Cache.db` or
   `io.mpv` are not identifiers.

   | Location | Entry name | Proves an app |
   |----------|------------|---------------|
   | `Library/Preferences` | `<id>.plist` | yes |
   | `Library/Saved Application State` | `<id>.savedState` | yes |
   | `Library/Containers` | `<id>` | yes |
   | `Library/Application Scripts` | `<id>` | yes |
   | `Library/Application Support` | `<id>` | no |
   | `Library/Caches` | `<id>` | no |
   | `Library/Logs` | `<id>` | no |
   | `Library/HTTPStorages` | `<id>` or `<id>.binarycookies` | no |
   | `Library/WebKit` | `<id>` | no |

2. **No installed app of the same vendor.** The vendor is the first two labels
   in lower case (`com.example`). If any installed bundle has an identifier of
   that vendor, nothing of the vendor is a leftover. Apps scatter data under
   related identifiers (helpers, updaters, licensing) that no bundle carries;
   matching whole vendors keeps those safe.
3. **Proof that it was an app.** The exact identifier has an entry in a
   location that only an app with windows or a sandbox writes to. Command-line
   tools also keep data in `Library/Application Support/<reverse-DNS name>`;
   they have no app bundle, so without this rule their data would always look
   uninstalled.
4. **No recent activity.** Nothing with an identifier of that vendor, in any
   of the locations, was modified within the age limit. An app that is
   installed somewhere hx did not look still writes its preferences and
   caches; this rule keeps it. All leftovers of a vendor are held back
   together, and the number held back is reported.

Leftovers are offered whatever their size: the point is to remove every trace
of the app, and preference files are small.

### Installed apps

Installed bundles are found by reading `CFBundleIdentifier` from `Info.plist`
(XML or binary; `Contents/Info.plist`, or `Info.plist` at the top for the iOS
layout) of:

- every `*.app` up to four directory levels below an app directory. A symlink
  to an app counts, because Safari is one on recent macOS; symlinked folders
  are not entered;
- every `*.app`, `*.appex` and `*.xpc` up to four levels inside such an app,
  without following symlinks. Helper apps can have a vendor of their own.

The app directories are `/Applications`, `~/Applications` and the config's
`app_dirs`. If no bundle at all is found, leftovers are not searched and a
warning says so: an empty list would make everything look uninstalled.

### Never offered

- Symlinks; a location that is itself a symlink is skipped. Hidden entries.
- Names starting with `com.apple.`, `org.cups.`, `org.python.`, `net.java.` or
  `com.oracle.`, in any letter case and for every kind. These belong to macOS
  or to runtimes without an app bundle in the app directories.
- Names in the config's `ignore` list: the name itself, or the name followed
  by a dot and anything.

### Size and age

One walk per candidate yields disk usage (allocated blocks, as in ADR-0005)
and the newest modification time of the entry and of everything inside it,
directories included. Directory times count here, unlike in `hx clean`,
because deleting a cache file changes only its directory, and that is a sign
of use. Symlinks are not followed.

Only two groups are walked: entries of vendors without an installed app, and
entries of stale locations. Data of installed apps is never measured.

### Unreadable entries

macOS denies a terminal without Full Disk Access some of `~/Library`. hx does
not act on partial information:

- a candidate that cannot be read completely is not offered and becomes a
  warning; if it carries an identifier, its whole vendor is held back;
- if a leftover location itself cannot be listed, no leftover is offered.

## Consequences

- A file is offered as a leftover only when its name, the list of installed
  apps, a proving location and a quiet period all agree. Nothing covers what
  still slips through except the user reading the list: deletion is permanent
  (ADR-0007).
- Much real debris is missed: data stored under an app's display name
  (`Application Support/Editor`), leftovers of one app while another app of
  the same vendor is installed, identifiers with two labels, group containers
  and launch agents. Users see fewer leftovers than a dedicated uninstaller
  finds.
- Right after an app is removed its leftovers are still "recent" and are held
  back. The note names the count; `--older-than 0d` lists them.
- An app kept outside the app directories and not used for longer than the
  age limit is treated as uninstalled, and its data is offered for deletion.
  `app_dirs` and `ignore` are the remedies; the documentation names this case.
- One new dependency, `plist`, for binary property lists.

## Alternatives considered

- Matching by exact identifier, or identifier prefix, instead of vendor: finds
  more, and offers the shared data of suites whose apps are still installed.
- Matching `Application Support` directories by app display name: needs the
  name of an app that is gone, and that directory is full of system and
  command-line tool data with arbitrary names.
- Asking Spotlight or Launch Services which apps exist: finds apps anywhere on
  disk, but cannot run or be tested off macOS, and returns nothing when
  indexing is off. It can be added later as a second source of installed
  apps without changing the rules.
- A fixed list of known cache directories per tool: precise, and out of date
  as soon as a tool changes; the age rule needs no list.
- Per-item age for leftovers instead of per-vendor age: an old support
  directory would be offered while the same app's preferences were written
  yesterday.
