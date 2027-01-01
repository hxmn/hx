# CHOICE-0016: Which size `hx clean --zero-bytes` shows

- **Status:** pending
- **Question:** `hx clean` shows disk usage for directories. Does it do so for zero files?
- **Options:** disk usage; the length of the file; both.
- **Chosen:** the length. Zeros often take no space, as holes or on a file system that compresses, and
  every row would say 0 B. The length says how much was lost. See
  [ADR-0019](../adrs/ADR-0019-clean-zero-files.md).
- **If changed:** `to_scanned_file()` in `crates/hx-clean/src/files.rs`, with `disk_usage()` of
  `measure.rs`.
