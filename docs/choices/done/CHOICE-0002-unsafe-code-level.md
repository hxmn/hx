# CHOICE-0002: Level of the `unsafe_code` lint

- **Status:** accepted
- **Question:** The baseline sets `unsafe_code = "warn"`; hx has `"forbid"`. Which one holds?
- **Options:** the baseline's `warn`; the stricter `forbid`.
- **Chosen:** `forbid`, because hx has no unsafe code and the baseline would only loosen the rule.
  See [ADR-0015](../../adrs/ADR-0015-forbid-unsafe-code.md).
- **If changed:** set `unsafe_code = "warn"` in the root `Cargo.toml` and mark ADR-0015 obsolete.
