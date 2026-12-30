# CHOICE-0003: What the lite and the full test of `hx disk-info` do

- **Status:** accepted
- **Question:** `--allow-lite-test` and `--allow-full-test` were asked for without saying what they
  test. What do they do?
- **Options:** only the self-tests of the drive; only reads by hx; both; tests that also write.
- **Chosen:** both, and never a write. Lite: read speed and the short self-test, about 3 minutes.
  Full: read speed and the extended self-test, or a read of every byte where a drive has no
  self-test. With both flags the full test runs. See
  [ADR-0016](../../adrs/ADR-0016-disk-info-sources-root-and-tests.md).
- **If changed:** adapt `crates/hx-disk-info/src/testing/`, the help texts and
  `crates/hx/agents-help/disk-info.md`.
