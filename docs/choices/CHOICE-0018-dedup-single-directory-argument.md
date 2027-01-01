# CHOICE-0018: How `hx dedup` is told to work on one directory

- **Status:** pending
- **Question:** "When one folder is present" does not say how it is given. What is the command line?
- **Options:** an argument, `hx dedup <DIR>`; `--duplicates <DIR>` without `--originals`; a flag.
- **Chosen:** an argument. `--duplicates` alone already asks for the originals in a terminal and is an
  error elsewhere, so a forgotten `--originals` never deletes anything. See
  [ADR-0020](../adrs/ADR-0020-dedup-single-directory.md).
- **If changed:** `DedupArgs` in `crates/hx/src/cli.rs` and `complete_dirs()` in
  `crates/hx/src/commands/dedup/mod.rs`.
