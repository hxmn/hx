## hx mac-clean

Looks through a macOS home directory for two things: leftovers of apps that
are no longer installed, and disposable files that nothing has modified for a
while (caches, logs, Xcode build output, installers in Downloads). It reports
each one's size and age and deletes the confirmed ones. Deletion is
permanent; there is no trash and no undo.

### Synopsis

```
hx mac-clean [--kind <KIND>[,<KIND>]...] [--older-than <AGE>] [--min-size <SIZE>]
             [--home <DIR> --apps <DIR>...] [--dry-run | --yes] [--json]
```

### Arguments and flags

| Flag | Effect |
|------|--------|
| `--kind <KIND>` | Search only these kinds. Separate several with commas or repeat the flag. Default: every kind that the config file does not turn off. A kind named here is searched even when the config file turns it off. |
| `--older-than <AGE>` | List only what has not been modified for at least AGE. Default: `30d`. AGE is a whole number and a unit: `d` days, `w` weeks, `m` months (30 days), `y` years (365 days). `0d` removes the age limit. Note that `m` is months, not minutes. |
| `--min-size <SIZE>` | Smallest `cache`, `log`, `xcode` or `installer` item to list. Default: `1M`. SIZE is a whole number of bytes, or a whole number followed by `K`, `M` or `G` (KiB, MiB, GiB). `0` lists every size. Leftovers are listed whatever their size. |
| `--home <DIR>` | Scan DIR as the home directory instead of `$HOME`. Requires `--apps`. |
| `--apps <DIR>` | Search DIR for installed apps. Repeatable. When given, only these directories are searched; `/Applications`, `~/Applications` and the config file's `app_dirs` are not. Each DIR must exist. |
| `--dry-run`, `-n` | List what would be deleted. Deletes nothing. |
| `--yes`, `-y` | Delete everything listed, without asking. Cannot be combined with `--dry-run`. |
| `--json` | Print one JSON report on stdout instead of the table. Requires `--dry-run` or `--yes`. |

Outside a terminal, one of `--dry-run` or `--yes` is required. Without it the
command exits with code 2 and deletes nothing.

On macOS the command works on `$HOME`. On any other system it exits with
code 2 unless `--home` and `--apps` are given; that is meant for a macOS home
directory mounted from another machine.

### Workflow for agents

1. List: `hx mac-clean --dry-run --json`
2. Read `items` in the report. Narrow the listing with `--kind`,
   `--older-than` and `--min-size` until it contains only what should go.
   There is no flag for choosing single items; to keep one, add its name to
   `ignore` in the config file.
3. Delete: run the same command with `--yes` in place of `--dry-run`.

Do not run `hx mac-clean --yes` unless the user asked you to clean their Mac.
Leftovers are found by a heuristic and deleting them cannot be undone: when
the listing contains any, show it to the user and get their agreement before
you delete. `--kind cache,log,xcode,installer` leaves leftovers out.

### Kinds

| Kind | What | Where |
|------|------|-------|
| `leftover` | Data of an app that is no longer installed | The directories under "Leftovers" below |
| `cache` | Entries of the cache directory | `~/Library/Caches` |
| `log` | Entries of the log directory | `~/Library/Logs` |
| `xcode` | Build output, device support files, simulator caches | `~/Library/Developer/Xcode/DerivedData`, `~/Library/Developer/Xcode/iOS DeviceSupport`, `~/Library/Developer/Xcode/watchOS DeviceSupport`, `~/Library/Developer/Xcode/tvOS DeviceSupport`, `~/Library/Developer/CoreSimulator/Caches` |
| `installer` | `.dmg` and `.pkg` files | `~/Downloads`, not its subdirectories |

An item is one entry directly inside one of these directories: a file, or a
directory together with everything in it.

### Stale items

An entry is listed as `cache`, `log`, `xcode` or `installer` when both hold:

1. Nothing in it was modified for at least `--older-than`. What counts is the
   newest modification time of the entry and of every file and directory
   inside it.
2. Its disk usage is at least `--min-size`.

### Leftovers

An entry is listed as `leftover` when all of these hold:

1. Its name is a bundle identifier: three or more labels separated by dots,
   such as `com.example.Editor`, followed by the suffix its directory uses.

   | Directory | Entry name | Proves an app |
   |-----------|------------|---------------|
   | `~/Library/Preferences` | `<id>.plist` | yes |
   | `~/Library/Saved Application State` | `<id>.savedState` | yes |
   | `~/Library/Containers` | `<id>` | yes |
   | `~/Library/Application Scripts` | `<id>` | yes |
   | `~/Library/Application Support` | `<id>` | no |
   | `~/Library/Caches` | `<id>` | no |
   | `~/Library/Logs` | `<id>` | no |
   | `~/Library/HTTPStorages` | `<id>` or `<id>.binarycookies` | no |
   | `~/Library/WebKit` | `<id>` | no |

2. No installed app has an identifier with the same first two labels (the
   vendor, here `com.example`). One installed app of a vendor protects
   everything of that vendor. Installed apps are the `.app` bundles up to
   four levels deep in `/Applications`, `~/Applications` and the config
   file's `app_dirs`, and the helper apps, extensions and XPC services
   nested in them.
3. The same identifier has an entry in a directory marked "proves an app".
   Data that only a command-line tool wrote, for example
   `~/Library/Application Support/io.example.tool` with no preferences file,
   is never a leftover.
4. Nothing that carries an identifier of that vendor was modified for at
   least `--older-than`. One recent change holds back every leftover of the
   vendor. The number held back is printed in a note on stderr and is
   `summary.fresh_leftovers` in the JSON report.

Data stored under an app's display name (`~/Library/Application Support/Editor`)
is not recognised and stays.

When no app at all is found in the app directories, leftovers are not
searched and a warning says so. An empty list of installed apps would make
everything look uninstalled. When one of the directories in the table exists
but cannot be read, no leftover is listed either, because what is known
about each vendor is then incomplete.

An app that is installed outside the app directories and has not been used
for longer than `--older-than` looks uninstalled. Add its directory to
`app_dirs`, or its identifier to `ignore`, in the config file.

### Never listed

- Symlinks, and entries whose name starts with a dot.
- Entries whose name starts with `com.apple.`, `org.cups.`, `org.python.`,
  `net.java.` or `com.oracle.`. They belong to macOS or to runtimes that have
  no app bundle.
- Names in `ignore` in the config file.
- Entries that could not be read completely. They are counted in a warning
  and listed under `warnings` in the JSON report. On macOS the terminal may
  need Full Disk Access to read all of `~/Library`.

### Deletion

Each confirmed item is removed for good: a file is unlinked, a directory is
removed with everything in it. Symlinks inside a directory are removed, not
followed. Immediately before deleting, the path is checked again: it must be
an entry directly inside one of the directories above, must not have a
protected or hidden name, and must not be a symlink.

If deleting one item fails, the error is printed, the remaining items are
still deleted, and the exit code is 1. A directory whose deletion failed can
be partly gone. On macOS, deleting from `~/Library/Containers` can require
Full Disk Access for the terminal.

### Output

The table has the columns `SIZE`, `KIND`, `MODIFIED` and `PATH`, largest item
first. `MODIFIED` is the newest modification time inside the item; for a
leftover it is the newest one among everything of the same vendor. Paths are
shown relative to the scanned home directory, as `~/...`. Sizes are disk
usage, not apparent file size.

### JSON report

```json
{
  "schema_version": 1,
  "dry_run": false,
  "home": "/Users/u",
  "app_dirs": ["/Applications", "/Users/u/Applications"],
  "apps_found": 87,
  "kinds": ["leftover", "cache", "log", "xcode", "installer"],
  "leftovers_searched": true,
  "items": [
    {
      "path": "/Users/u/Library/Application Support/com.example.Editor",
      "kind": "leftover",
      "bundle_id": "com.example.Editor",
      "size_bytes": 734003200,
      "last_modified_unix": 1767900000,
      "age_days": 371,
      "status": "deleted",
      "error": null
    }
  ],
  "warnings": [
    { "path": "/Users/u/Library/Containers/com.example.Old", "message": "unreadable entries: 2" }
  ],
  "summary": { "found": 1, "found_bytes": 734003200, "deleted": 1, "deleted_bytes": 734003200, "failed": 0, "fresh_leftovers": 0 }
}
```

- `items` is sorted by `size_bytes`, largest first.
- `status` is `would_delete` in a dry run, otherwise `deleted` or `failed`;
  `error` holds the reason for `failed`.
- `bundle_id` is set for leftovers and `null` for the other kinds.
- `last_modified_unix` and `age_days` are `null` when the time is unknown.
- `kinds` lists the kinds that were searched.
- `leftovers_searched` is `false` when the `leftover` kind was not searched:
  it was not among `kinds`, or `apps_found` is 0.
- `warnings` lists what could not be read; those entries are not in `items`.
- `summary.fresh_leftovers` counts leftovers held back by rule 4 above.
- The exit code is 1 when `summary.failed` is greater than 0.

### Configuration

In the hx config file:

```toml
[mac-clean]
disable = ["installer"]                      # kinds that are not searched
ignore = ["com.example.tool", "Homebrew"]    # entry names that are never listed
app_dirs = ["/Volumes/Data/Applications"]    # more directories with installed apps
```

An `ignore` entry matches an entry with exactly that name, or with that name
followed by a dot and anything: `com.example.tool` also covers
`com.example.tool.plist` and `com.example.tool.helper`. Letter case does not
matter. `app_dirs` entries must be absolute paths. Unknown keys and unknown
kinds in `disable` are errors.
