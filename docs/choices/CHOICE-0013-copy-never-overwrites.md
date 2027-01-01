# CHOICE-0013: What a run without a format does when a file exists

- **Status:** pending
- **Question:** `cp a b` and `mv a b` replace `b`. With a format, a taken name gets a counter. What
  happens without one?
- **Options:** replace like `cp`; a counter, as with a format; fail.
- **Chosen:** a counter: `hx copy a.txt b.txt` makes `b-1.txt` if `b.txt` has other content. One rule
  for all runs, and no run loses a file. See [ADR-0018](../adrs/ADR-0018-copy-and-move.md).
- **If changed:** `Planner::place()` in `crates/hx-transfer/src/assign.rs`, and a flag such as
  `--overwrite` in `TransferArgs` in `crates/hx/src/cli.rs`.
