## hx dedup

Compares two directories by file content. Every file below the duplicates
directory whose exact content also exists somewhere below an originals
directory is a duplicate. hx lists the duplicates with the original each one
matches, then deletes them or replaces each with a link to its original.
Originals are never changed. Deletion is permanent; there is no trash and no
undo.

With a single directory, `hx dedup <DIR>`, the files below it are compared with
each other instead, and one file of each content stays. See "One directory".

### Synopsis

```
hx dedup <DIR> [--mode <MODE>]
         [--min-size <SIZE>] [--hidden] [--dry-run | --yes] [--json]
hx dedup [--duplicates <DIR>] [--originals <DIR>]... [--mode <MODE>]
         [--min-size <SIZE>] [--hidden] [--dry-run | --yes] [--json]
```

### Arguments and flags

| Flag | Effect |
|------|--------|
| `<DIR>` | Remove duplicates inside this one directory. Cannot be combined with `--duplicates` or `--originals`. |
| `--duplicates <DIR>` | The directory to remove duplicates from. |
| `--originals <DIR>` | A directory with the files to keep. Repeatable. |
| `--mode <MODE>` | What happens to each duplicate: `delete` (default), `symlink` or `hardlink`. See "Modes". |
| `--min-size <SIZE>` | Smallest file compared, on both sides. Default: `1`, so empty files are never duplicates. SIZE is a whole number of bytes, or a whole number followed by `K`, `M` or `G` (KiB, MiB, GiB). `0` includes empty files. |
| `--hidden` | Also compare hidden files and the files in hidden directories (names starting with a dot), on both sides. |
| `--dry-run`, `-n` | List the duplicates. Changes nothing. |
| `--yes`, `-y` | Act on every duplicate listed, without asking. Cannot be combined with `--dry-run`. |
| `--json` | Print one JSON report on stdout instead of the table. Requires `--dry-run` or `--yes`. Never asks for a directory. |

Without `<DIR>`, when `--duplicates` or `--originals` is missing and stdin, stdout and stderr
are all terminals and `--json` is not given, hx asks for it. Otherwise a missing directory is an
invalid invocation: exit code 2, nothing changed. Agents must always pass
`<DIR>` or both flags.

Outside a terminal, one of `--dry-run` or `--yes` is required. Without it the
command exits with code 2 and changes nothing.

The directories must exist. `--duplicates` must not be an originals
directory, inside one, or contain one (exit code 2): every file would match
itself.

### Workflow for agents

1. List: `hx dedup --duplicates <DIR> --originals <DIR> --dry-run --json`, or
   `hx dedup <DIR> --dry-run --json`
2. Read `files` in the report. Narrow it with `--min-size` if needed. There is no flag
   for choosing single files.
3. Act: run the same command with `--yes` in place of `--dry-run`.

Do not run `hx dedup --yes` unless the user asked you to remove or link the
duplicates. Show them the listing and the mode first.

### What is a duplicate

- A regular file below `--duplicates` with exactly the same bytes as a
  regular file anywhere below an `--originals` directory. File names, paths
  and times do not matter.
- Files below `--duplicates` are not compared with each other: two copies
  that exist only there both stay. `hx dedup <DIR>` compares them.
- When several originals have the same content, the first by path is the one
  listed and linked to.
- Symlinks are never followed and never listed, on either side; nor are
  sockets, FIFOs and devices.
- A file that is already the same file as an original (a hard link to it) is
  left out and counted in a note.
- Files and directories that cannot be read are left out and counted in a
  warning.

Content is compared by BLAKE3 hash. Only files whose size occurs on both
sides are read. Right before a duplicate is deleted or replaced, it and its
original are compared byte for byte; if they differ, or either is no longer a
regular file, nothing is done to it and it counts as failed.

### One directory

`hx dedup <DIR>` finds the files below `<DIR>` that have exactly the same
content. Of each such group one file is the original and stays:

1. the one with the shortest path, counted in characters;
2. among those, the one with the earliest modification time;
3. among those, the first by path.

Every other file of the group is a duplicate of it. For example `a.jpg` stays,
and `a copy.jpg` and `backup/a.jpg` are duplicates. Everything else in this
reference holds as well, with `<DIR>` as both the duplicates and the originals
directory: only files whose size occurs more than once are read, a hard link to
the original is left out, and directories that become empty are removed in
`delete` mode.

Identical files can be there on purpose, for example in source trees, app
bundles and backups. hx does not know: check the list before `--yes`.

### Modes

| Mode | What happens to a duplicate |
|------|-----------------------------|
| `delete` | It is deleted. Afterwards, directories below `--duplicates` that held a deleted file and are now empty are removed too, up to but not including `--duplicates` itself. Directories that were empty before stay. |
| `symlink` | It is replaced by a symbolic link to the absolute path of its original. |
| `hardlink` | It is replaced by a hard link to its original, so both names share one file. `--duplicates` and every `--originals` directory must be on the same file system (exit code 2 otherwise). |

A replacement is made under a temporary name in the same directory
(`.<name>.hx-dedup-tmp`) and renamed over the duplicate, so its path never
goes missing. The duplicate's own permissions and times are not kept.

If acting on one file fails, the error is printed, the remaining files are
still processed, and the exit code is 1.

### Hash cache

Hashes are kept in `$XDG_CACHE_HOME/hx/dedup-hashes.json` when
`XDG_CACHE_HOME` is an absolute path, else in
`~/.cache/hx/dedup-hashes.json`, on Linux and macOS alike. An entry is reused
while the file's path, size, modification time and inode are unchanged, so a
second run over the same directories reads only what changed. Files no longer
found below a scanned directory are dropped from the cache. The cache only
saves time: a stale entry can never cause a file to be changed, because of
the byte-for-byte comparison. A cache that cannot be read or written is a
warning, not an error. Deleting the file is always safe.

### Output

The table has the columns `SIZE`, `DUPLICATE` and `ORIGINAL`, sorted by
duplicate path. Paths below the current directory are shown relative to it,
paths below the home directory as `~/...`. The last line says what was done:
`Deleted N files (X)`, `Replaced N files with symlinks (X)` or
`Replaced N files with hardlinks (X)`, then the number of removed empty
directories and of failures, if any.

### JSON report

```json
{
  "schema_version": 1,
  "dry_run": false,
  "mode": "delete",
  "duplicates": "/home/u/Downloads/phone-export",
  "originals": ["/home/u/Pictures/library"],
  "cache": "/home/u/.cache/hx/dedup-hashes.json",
  "files": [
    {
      "path": "/home/u/Downloads/phone-export/IMG_0012.jpg",
      "original": "/home/u/Pictures/library/2026/06/IMG_0012.jpg",
      "size_bytes": 4299161,
      "status": "deleted",
      "error": null
    }
  ],
  "warnings": [
    { "path": "/home/u/Pictures/library/locked", "message": "Permission denied (os error 13)" }
  ],
  "summary": {
    "duplicate_files": 120, "original_files": 48210, "hashed": 310, "cache_hits": 0,
    "already_linked": 0, "found": 1, "found_bytes": 4299161,
    "done": 1, "done_bytes": 4299161, "failed": 0, "removed_dirs": 0
  }
}
```

- `duplicates` and `originals` are the canonical directories; every path is
  absolute. With `hx dedup <DIR>`, `duplicates` is that directory and
  `originals` holds only the same one.
- `files` is sorted by `path`. `status` is `would_delete`, `would_symlink`
  or `would_hardlink` in a dry run, otherwise `deleted`, `symlinked`,
  `hardlinked` or `failed`; `error` holds the reason for `failed`.
- `cache` is the cache file, or `null` when neither `XDG_CACHE_HOME` nor
  `HOME` is set.
- `warnings` lists what could not be read; those files are not compared.
- `summary.duplicate_files` and `summary.original_files` count the files of
  at least `--min-size` on each side; with `hx dedup <DIR>` both are the number
  of files below it. `hashed` counts files read to hash
  them, `cache_hits` hashes taken from the cache, `already_linked` files left
  out because they are hard links of an original, `removed_dirs` the empty
  directories removed after deleting.
- The exit code is 1 when `summary.failed` is greater than 0.
