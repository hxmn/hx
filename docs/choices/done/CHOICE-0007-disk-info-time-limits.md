# CHOICE-0007: How long `hx disk-info` waits for a device

- **Status:** accepted
- **Question:** A test hung on an SD card without a word. How long may a read take, and what happens
  then?
- **Options:** 30 seconds, which gives up on drives that would still report a bad sector; 3 minutes;
  no limit, but show the wait.
- **Chosen:** 3 minutes for one read, and the wait is shown after 5 seconds. Then the tests end and
  the verdict is `FAILING`. Reads that fail may take 10 minutes in all. See
  [ADR-0016](../../adrs/ADR-0016-disk-info-sources-root-and-tests.md).
- **If changed:** the constants that end with `_LIMIT` in `crates/hx-disk-info/src/testing/` and
  `crates/hx-disk-info/src/tool.rs`.
