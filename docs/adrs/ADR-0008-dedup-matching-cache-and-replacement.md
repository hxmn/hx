# ADR-0008: How `hx dedup` matches files, caches hashes and replaces duplicates

- Status: Accepted, amended by [ADR-0020](ADR-0020-dedup-single-directory.md) for a single directory
- Date: 2026-12-01

## Context

PLAN-0003 asks for `hx dedup --duplicates DIR --originals DIR`: hash every file
in the originals, then walk the duplicates and remove every file whose
content is already present in the originals. Hashes are cached in the home
directory so that a second run over the same originals is fast. A
`--mode delete|symlink|hardlink` flag chooses what happens to a duplicate:
it is deleted, or replaced with a symbolic or hard link to its original.

The command changes or removes files permanently, and the two trees are
typically large (photo libraries, backup copies), so the questions are what
counts as a match, how the result stays correct when the cache is wrong,
and how a replacement can never lose data.

## Decision

### What is a duplicate

- A duplicate is a regular file below `--duplicates` whose content is
  byte-for-byte identical to a regular file anywhere below one of the
  `--originals` directories. Names and relative paths do not matter. The
  owner chose this on 2026-12-01 over "same relative path and same content".
- Duplicates are only compared with originals, not with each other: two
  identical files that exist only below `--duplicates` both stay.
- When several originals have the content, the first by path is the
  original of record (the target of a link).
- Symlinks are never followed and never listed, on either side. Neither are
  sockets, FIFOs and devices.
- Hidden entries (names starting with a dot) and everything below hidden
  directories are skipped on both sides unless `--hidden` is given, as in
  `hx clean`.
- Files smaller than `--min-size` are skipped on both sides. The default is
  `1`: empty files all "match" each other, and markers such as `.keep` or
  `__init__.py` are not worth a question.
- A duplicate that is already the same file as an original (same device and
  inode: a hard link, or the same file seen through a bind mount) is not
  listed; it is counted as `already_linked`. Deleting or replacing it would,
  through a bind mount, destroy the original itself.
- `--duplicates` and `--originals` must not overlap: after canonicalisation
  neither may be equal to or inside the other. Otherwise every file would
  match itself. Overlap is a usage error (exit 2).

### Hashing

- BLAKE3 (crate `blake3`), 256 bits, streamed. It is several times faster
  than SHA-256, and a collision is not a practical concern.
- Only files whose size occurs on both sides are hashed. A file whose size
  no file on the other side has cannot match, and in a photo library or a
  backup most sizes are unique. The result is the same as hashing
  everything; only less is read.
- Files are hashed in parallel (`rayon`).
- A file that cannot be read is left out with a warning.

### The hash cache

- One JSON file, `$XDG_CACHE_HOME/hx/dedup-hashes.json` when that variable
  is an absolute path, else `$HOME/.cache/hx/dedup-hashes.json`, on Linux
  and on macOS alike (the config file follows the same rule). With neither
  variable set, the command runs without a cache.
- Keyed by canonical absolute path. An entry is reused only while the
  file's size, modification time (nanoseconds) and inode are unchanged.
  The ctime is not part of the key: creating a hard link changes the ctime
  of the original, so `--mode hardlink` would invalidate its own cache.
- Both sides are cached, so `--dry-run` followed by `--yes` hashes nothing
  the second time.
- Entries below a scanned root whose file was not seen in this scan are
  dropped. Entries of other directories stay.
- The file carries `"version": 1`. A file that is missing is an empty
  cache; one that cannot be parsed or has another version is replaced, with
  a warning. Paths that are not valid UTF-8 are hashed but not cached.
- It is written to a temporary file next to it and renamed, so a crash or a
  second hx process never leaves a torn file (the last writer wins). While
  hashing it is written at least every 30 seconds, so an interrupted first
  run over a large tree keeps most of its work.
- A cache that cannot be read or written is a warning, never a failure.

### The cache is a hint; verification decides

A cached hash can be wrong (a file rewritten with its old size and time),
and a file can change between the scan and the action. So before acting on
a duplicate, hx checks again, independently of the scan:

1. the duplicate is still a regular file (not a symlink) below the
   `--duplicates` root;
2. the original is still a regular file;
3. the two are not the same inode;
4. their contents are equal, compared byte for byte.

If any check fails, nothing is done to that file and it counts as a
failure (exit 1). The listing of a dry run is based on hashes alone.

### Modes

| `--mode` | What happens to a duplicate |
|----------|-----------------------------|
| `delete` (default) | It is unlinked. Directories below `--duplicates` that this left empty are then removed, up to but not including the root. Directories that were empty before are left alone. |
| `symlink` | It is replaced by a symbolic link to the absolute, canonical path of its original. |
| `hardlink` | It is replaced by a hard link to its original. Both must be on the same file system; when the roots are on different devices, `--mode hardlink` is a usage error (exit 2), and a single file on another device fails. |

A replacement never leaves the duplicate's path missing: the link is
created under a temporary name in the same directory
(`.<name>.hx-dedup-tmp`) and renamed over the duplicate. If the rename
fails, the temporary link is removed. The replaced file's own permissions,
owner and times are not kept: a hard link shares the original's, a symlink
has its own.

### Interaction

`hx dedup` with no arguments asks for both directories, scans, shows what
would be done and asks for confirmation (the owner's wish, 2026-12-01).
More precisely: a missing `--duplicates` or `--originals` is asked for when
all three standard streams are terminals and `--json` is not given;
otherwise it is a usage error (exit 2). The answer must name an existing
directory (the question repeats until it does); a leading `~/` is expanded
with `$HOME`, since no shell sees the answer. Esc or an empty answer cancels
(exit 0, nothing changed), Ctrl-C exits 130. Only one originals directory
can be given this way; more need the flag.

After that, the same as `hx clean` and `hx mac-clean`: the listing, then "all / edit
selection / no", `--dry-run`, `--yes`, `--json` (which requires one of
them), and no prompt unless all three standard streams are terminals. The
question names the action: `Delete all 3 files`, `Symlink all 3 files`,
`Hardlink all 3 files`. The listing is sorted by duplicate path.

## Consequences

- A run over a large tree costs one walk of each side, plus one read of
  every file whose size occurs on both sides, minus what the cache knows.
  Acting on a duplicate reads it and its original once more. That doubles
  the reading of what is actually removed, and is the price of never
  trusting the cache with a deletion.
- The cache file grows with the number of files hashed: about 200 bytes per
  file, 20 MB for 100 000 files. It is loaded whole.
- Symlinks made by `--mode symlink` are absolute: they keep working when the
  duplicates directory moves, and break when the originals move.
- Removing empty directories happens only in `delete` mode and only for
  directories that held a deleted file.
- Windows is not supported: symlink creation is Unix-only code.

## Alternatives considered

- Matching by relative path and content (a mirror comparison). The owner
  chose content anywhere.
- A non-cryptographic hash (xxHash): faster still, but then a match would
  rest on the byte comparison alone; with BLAKE3 the dry-run listing is
  already trustworthy.
- Trusting the hash without a byte comparison: half the reading, but a
  stale cache entry or a concurrent write could delete a file that has no
  copy.
- Hashing every original whether or not its size occurs among the
  duplicates, as a literal reading of "scan the originals" suggests: same
  result, much more reading on the first run.
- SQLite for the cache: queries without loading everything, at the cost of
  a C dependency and a schema. Revisit if the JSON file becomes too large.
- Relative symlinks: survive moving both trees together, break when only
  one moves, and are harder to read in a listing.
- Comparing duplicates among themselves: a different feature; out of scope.
