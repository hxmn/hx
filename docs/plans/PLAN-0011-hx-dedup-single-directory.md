# PLAN-0011 `hx dedup <DIR>`: plan

| | |
|---|---|
| Status | Implemented in the commits that follow this plan |
| Date | 2027-01-01 |
| Delivers | `hx dedup <DIR>`, in the next release |
| Decisions | [ADR-0020](../adrs/ADR-0020-dedup-single-directory.md); [CHOICE-0018](../choices/CHOICE-0018-dedup-single-directory-argument.md), [CHOICE-0019](../choices/CHOICE-0019-dedup-shortest-path.md) |

## 1. Goal

**PLAN-0011.** Find files with the same content inside one directory, keep the
one with the shortest path, then the oldest, and remove or link the others.

```
$ hx dedup ~/Photos
      SIZE  DUPLICATE                   ORIGINAL
   4.1 MiB  ~/Photos/IMG_12 copy.jpg    ~/Photos/IMG_12.jpg
   4.1 MiB  ~/Photos/backup/IMG_12.jpg  ~/Photos/IMG_12.jpg

Found 2 duplicates (8.2 MiB).
Delete all 2 files (8.2 MiB)? [y]es / [e]dit selection / [N]o:
```

## 2. Layout

```
crates/hx-dedup/src/
  model.rs   Dirs: a single directory, or separate ones
  single.rs  find_in_dir(), and which file stays
```

## 3. Steps

- [x] Domain logic with unit tests.
- [x] Argument, help, agent reference, end-to-end tests, README.

## 4. Out of scope

- Another order of preference, or a flag for it.
- Several directories whose files are all compared with each other.
