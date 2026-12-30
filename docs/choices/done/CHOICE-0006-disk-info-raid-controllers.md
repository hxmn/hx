# CHOICE-0006: The verdict on an array of a RAID controller

- **Status:** accepted
- **Question:** `smartctl` finds all drives behind a MegaRAID controller, but not which array they
  belong to or whether one is missing. What does `hx disk-info` say about one array?
- **Options:** always `HEALTH UNKNOWN`; judge it by all drives behind the controller, with a line
  that says what is hidden; ask `storcli`, which few have installed.
- **Chosen:** all drives behind the controller, with the line. A failing drive behind the controller
  matters even when it belongs to another array, and its id is named. See
  [ADR-0016](../../adrs/ADR-0016-disk-info-sources-root-and-tests.md).
- **If changed:** `verdict()` in `crates/hx-disk-info/src/verdict.rs`, and `assess_drive()` in
  `verdict/drive.rs`.
