# CHOICE-0015: Whether `hx clean --zero-bytes` lists empty files

- **Status:** pending
- **Question:** "Files that have only zero bytes" can also be read as files with a length of 0. Are
  those listed too?
- **Options:** only files with content that is all zeros; those and empty files; only empty files.
- **Chosen:** only files with content. They are what the drive damaged, and only they have a size to
  add up. Empty files such as `__init__.py` are usually intended. See
  [ADR-0019](../adrs/ADR-0019-clean-zero-files.md).
- **If changed:** the `metadata.len() > 0` test in `crates/hx-clean/src/files.rs` and the result of
  `has_only_zeros()` for an empty file in `crates/hx-clean/src/zero.rs`.
