# CHOICE-0014: What a format can contain

- **Status:** pending
- **Question:** The request names `%YYYY` and `%MM`. What else is there, and what becomes of the
  extension with `--format-filename`?
- **Options:** dates only; also parts of the name; also camera and place. The extension is kept by
  itself, or only if the format says so.
- **Chosen:** `%YYYY`, `%YY`, `%MM`, `%DD`, `%HH`, `%mm`, `%ss`, `%name`, `%ext` and `%%`. The
  extension is kept by itself unless the format has `%ext`. `%mm` needs `%HH`, so that minutes are
  not taken for the month. See [ADR-0018](../adrs/ADR-0018-copy-and-move.md).
- **If changed:** `Token` in `crates/hx-transfer/src/format.rs`.
