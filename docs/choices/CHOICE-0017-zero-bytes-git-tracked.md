# CHOICE-0017: Whether `hx clean --zero-bytes` offers files that git tracks

- **Status:** pending
- **Question:** `hx clean` never deletes what git tracks. Does that hold for zero files?
- **Options:** keep them and print a note for each; offer them like the others.
- **Chosen:** keep them and print a note. If the drive damaged one, `git restore` brings it back; if it
  was committed like that, it is intended. See [ADR-0019](../adrs/ADR-0019-clean-zero-files.md).
- **If changed:** the call of `check_git()` in `crates/hx/src/commands/clean/zero/mod.rs`.
