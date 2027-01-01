# ADR-0018: How `hx copy` and `hx move` name, date and place files

- Status: provisional
- Date: 2027-01-01

## Context

PLAN-0009 asks for commands with a contract like `cp` and `mv` that can build a
new directory structure from a format, and for a counter when names collide.
The files are typically photos, often without a second copy, so a run must
never lose one.

## Decision

### The owner's answers, 2027-01-01

- The date of a file is that in its metadata, else one in its name, else its
  modification time.
- The counter goes before the extension: `IMG_0001-1.jpg`.
- A file whose content is already at its target is skipped. `hx move` leaves
  it where it is.
- With a format, every file is handled, not only photos and videos. Hidden
  ones need `--hidden`.

### One crate for two commands

Both commands differ only in the last step, so they share the crate
`hx-transfer`, one module in the binary and one page for agents.

### Never overwrite

- hx does not overwrite a file, with or without a format
  ([CHOICE-0013](../choices/CHOICE-0013-copy-never-overwrites.md)). A taken name
  gets a counter.
- The name is claimed by creating an empty file, which fails if there is one,
  and the file is then renamed over that. This needs nothing from the file
  system. `renameat2` with `RENAME_NOREPLACE` does not work on every one, nor do
  hard links.
- A copy is written under a temporary name in the target directory
  (`.hx-<pid>-<number>.tmp`), so a broken run leaves no half file under a real
  name.
- `hx move` renames. Between file systems it copies, syncs the copy to the
  disk, and only then deletes the source.
- Since nothing is destroyed, neither command asks
  ([CHOICE-0012](../choices/CHOICE-0012-copy-without-asking.md)).

### Without a format

- As with `cp -r` and `mv`: below DST if that is a directory, else as DST.
  Directories need no `-r`. Everything is included: hidden files, symlinks as
  symlinks, empty directories.
- A directory that is moved to a free name is renamed as a whole. If the name is
  taken by a directory, the two are merged; `mv` refuses that.
- Copies keep the permissions and the modification time. `cp` without `-p` does
  not, but a later run may need that time as the date.

### With a format

- DST is always the directory the format starts from, created if missing, so a
  second run gives the same paths as the first.
- Without `--format-dir`, files keep their directory relative to SRC.
- Symlinks in SRC are left out and counted.
- DST can be inside SRC; it is then not searched. SRC and DST can be the same
  directory, which sorts it in place.
- `hx move` removes the directories it emptied, but not SRC.

### Dates

- EXIF has the time on the clock of the camera. It is used as it is.
- MP4, MOV and Matroska files have UTC, which becomes the time zone of the
  computer, unless the file names an offset (SPEC-0010).
- Without this the evening of 31 December ends up in the wrong year.

### Dependencies

- `nom-exif` reads the dates of JPEG, HEIC, TIFF, PNG, WebP, several RAW
  formats, MP4, MOV and Matroska. It is pure Rust and fuzz-tested.
  `kamadak-exif` reads no videos. Calling `exiftool` would need an
  installation.
- `chrono`, which `nom-exif` returns its dates in, knows the time zone.
  It is no longer maintained (RUSTSEC-2026-0543), but has no known
  vulnerability. The owner accepted it for 0.5.0 on 2027-01-01, and `deny.toml`
  ignores this one advisory until BACKLOG-0009 is done.
- `nom-exif` uses `nom` 8 and, through `iso6709parse`, `nom` 7. `deny.toml`
  allows the older one.

## Consequences

- A second run compares each file with the one at its target, byte for byte.
  That reads both, and is what makes a broken run safe to repeat.
- A file with a counter in a dry run can get another one in the real run if the
  directory changes in between.
- On Linux, a move between file systems loses extended attributes and the
  owner of the file.

## Alternatives considered

- One crate for each command: the same code twice, or an exception to ADR-0001.
- `hx copy --move`: one command less, but not what `cp` and `mv` have taught.
- The `strftime` codes (`%Y/%Y-%m`): well known to programmers, but the owner
  asked for `%YYYY`.
