# CHOICE-0012: Whether `hx copy` and `hx move` ask first

- **Status:** pending
- **Question:** Commands that delete show a list, ask, and need `--yes` outside a terminal. Do
  `hx copy` and `hx move` do that too?
- **Options:** ask like `hx dedup`; start at once like `cp` and `mv`; ask only with a format.
- **Chosen:** start at once. The contract is that of `cp` and `mv`, and nothing is overwritten or
  deleted. `--dry-run` shows where everything would go. See
  [ADR-0018](../adrs/ADR-0018-copy-and-move.md).
- **If changed:** `run()` in `crates/hx/src/commands/transfer/mod.rs`, with `choose_rows` of
  `crates/hx/src/ui/listing.rs`.
