# PLAN-0010 `hx clean --zero-bytes`: plan

| | |
|---|---|
| Status | Implemented in the commits that follow this plan |
| Date | 2027-01-01 |
| Delivers | `hx clean --zero-bytes`, in the next release |
| Decisions | [ADR-0019](../adrs/ADR-0019-clean-zero-files.md); [CHOICE-0015](../choices/CHOICE-0015-zero-bytes-empty-files.md), [CHOICE-0016](../choices/CHOICE-0016-zero-bytes-size.md), [CHOICE-0017](../choices/CHOICE-0017-zero-bytes-git-tracked.md) |

## 1. Goal

**PLAN-0010.** List every file that a faulty drive left with only zero bytes,
with its size and the total, and delete the confirmed ones.

```
$ hx clean --zero-bytes /mnt/storage
      SIZE  MODIFIED      FILE
   1.2 GiB  2 years ago   /mnt/storage/video/trip.mov
   4.1 MiB  3 months ago  /mnt/storage/photos/IMG_0412.jpg

Found 2 files with only zero bytes (1.2 GiB).
Delete all 2 files (1.2 GiB)? [y]es / [e]dit selection / [N]o:
```

## 2. Layout

```
crates/hx-clean/src/
  files.rs   scan_files(): the files below the roots
  zero.rs    has_only_zeros(), find_zero_files(), delete_zero_file()
crates/hx/src/commands/clean/zero/
  mod.rs     run()
  render.rs  table, summary lines
  report.rs  JSON report
```

## 3. Steps

- [x] The git guard, the roots, deletion and the report entries of `hx clean`
      work for files too.
- [x] Domain logic with unit tests.
- [x] Flag, help, agent reference, end-to-end tests, README.

## 4. Out of scope

- Files that are only partly zero.
- Restoring damaged files.
