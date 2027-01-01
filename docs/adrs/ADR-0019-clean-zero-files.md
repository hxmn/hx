# ADR-0019: How `hx clean --zero-bytes` finds and deletes zero files

- Status: provisional
- Date: 2027-01-01

## Context

A faulty drive can leave files with their name and length, but with every byte
zero. Nothing in such a file is worth keeping, yet it looks intact in a
listing. The owner wants `hx clean` to list all of them with their size and to
ask before deleting them. Unlike the directories of ADR-0004, they cannot be
regenerated.

## Decision

### A mode of `hx clean`

`--zero-bytes` replaces the search for directories: a run does one or the
other. The flags `--older-than`, `--hidden`, `--dry-run`, `--yes` and `--json`
and the question keep their meaning. An age is that of the file itself. The
`[clean]` config section holds rules for directories and does not apply.

### What counts

A zero file is a regular file that is not empty and has no byte other than
zero. Names, types and sizes do not matter. Empty files are common and
intended (`__init__.py`, `.gitkeep`), so they are left out
([CHOICE-0015](../choices/CHOICE-0015-zero-bytes-empty-files.md)).

### Walk

Every directory below the roots is entered, also `node_modules` and the like,
which ADR-0004 leaves out: damage does not stop at them. Left out are hidden
files and directories unless `--hidden` is given, version-control directories,
`~/Library` on macOS, and symlinks.

A file is read up to its first byte that is not zero, so nearly every intact
file costs one short read. Files are read in parallel.

### Git guard

A zero file that git tracks is reported and not offered
([CHOICE-0017](../choices/CHOICE-0017-zero-bytes-git-tracked.md)).

### Size

The size is the length of the file
([CHOICE-0016](../choices/CHOICE-0016-zero-bytes-size.md)).

### Deletion

Right before it is deleted, a file is checked to be a regular file and is read
once more in full. A file that has other content by then is kept and counts as
failed. Directories that become empty stay.

## Consequences

- Some programs write files of zeros on purpose: unfinished downloads that
  reserve their space, new disk images, swap files. hx cannot tell them apart.
  The help says so, and the list and the checklist are there to sort them out.
- Deleting reads every zero file a second time.
- Files that are only partly zero are not found.

## Alternatives considered

- A command of its own: same flags, same question, same purpose as
  `hx clean`, and the owner asked for an option.
- Finding holes with `SEEK_DATA` instead of reading: faster for sparse files,
  but not every file system reports them, and zeros that were written are no
  holes.
- Trusting size and modification time instead of the second read: a drive
  that returned zeros once may return the data the next time.
