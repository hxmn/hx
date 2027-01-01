# CHOICE-0019: What the shortest path is in `hx dedup <DIR>`

- **Status:** pending
- **Question:** The file with the shortest path stays. Is that the fewest characters or the fewest
  directories?
- **Options:** characters; directories, then age; directories, then characters.
- **Chosen:** characters. In one directory `photo.jpg` then wins over `photo copy.jpg` and
  `photo (1).jpg`, whatever their times are. See
  [ADR-0020](../adrs/ADR-0020-dedup-single-directory.md).
- **If changed:** `rank()` in `crates/hx-dedup/src/single.rs`.
