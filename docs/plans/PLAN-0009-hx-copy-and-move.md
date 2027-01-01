# PLAN-0009 `hx copy` and `hx move`: plan

| | |
|---|---|
| Status | Implemented in the commits that follow this plan |
| Date | 2027-01-01 |
| Delivers | `hx copy` and `hx move`, in the next release |
| Decisions | [ADR-0018](../adrs/ADR-0018-copy-and-move.md); [CHOICE-0012](../choices/CHOICE-0012-copy-without-asking.md), [CHOICE-0013](../choices/CHOICE-0013-copy-never-overwrites.md), [CHOICE-0014](../choices/CHOICE-0014-copy-format-tokens.md) |

## 1. Goal

**PLAN-0009.** `hx copy SRC DST` and `hx move SRC DST` work like `cp -r` and
`mv`. With `--format-dir` and `--format-filename` they build new directories
and names, above all from the date a photo or video was taken.

```
$ hx copy --format-dir "%YYYY/%YYYY-%MM" ~/MyPhotos ~/SortedPhotos
Copied 1204 files (5.1 GiB); 3 skipped (already there).
note: 12 files have no date in their metadata or name; used the modification time
```

## 2. Behaviour

`hx copy|move [--format-dir <FORMAT>] [--format-filename <FORMAT>] [--hidden]
[--dry-run] [--json] <SRC>... <DST>`. Formats, rules and the JSON report are
described in `crates/hx/agents-help/copy-move.md`.

1. Find the files below the sources (`hx_transfer::scan`).
2. With a format that has a date, find the date of each (`date`).
3. Give each file a target, with a counter where a name is taken, or skip it
   because the same content is there (`plan`).
4. Copy or move file by file (`carry_out`). A dry run stops before this.
5. Summary on stdout, notes and errors on stderr; or one JSON object.

## 3. Layout

```
crates/hx-core/src/files.rs  comparing files, removing emptied directories
crates/hx-transfer/src/
  model.rs      Action, Kind, Item, FileDate, Warning
  format.rs     Format: reading and applying --format-dir and --format-filename
  name.rs       a file name in two parts; numbered targets
  name_date.rs  a date in a file name
  date.rs       the date of a file: metadata, name, modification time
  scan.rs       what is below a source
  plan.rs       which file goes where
  carry.rs      carry_out(): doing it
  place.rs      putting one file in place without overwriting another
crates/hx/src/commands/transfer/
  mod.rs        run()
  render.rs     table of a dry run, summary line, notes
  report.rs     Summary, JSON report
```

## 4. Steps

- [x] Questions to the owner: files without a date, the counter, same content,
      which files.
- [x] Helpers shared with `hx dedup` moved to `hx-core`.
- [x] Domain crate with unit tests.
- [x] Commands, help, agent reference, end-to-end tests.
- [x] Runs on real JPEG, HEIC, MOV and MP4 files and across two file systems.

## 5. Out of scope

- Overwriting, `-i`, `-u` and other flags of `cp` and `mv`.
- Keeping sidecar files (`.xmp`, `.aae`) next to their photo
  ([BACKLOG-0007](../backlog/BACKLOG-0007-sidecar-files.md)).
- Tokens for the camera or the place. A config section.
