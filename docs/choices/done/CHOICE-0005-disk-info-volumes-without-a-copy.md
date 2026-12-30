# CHOICE-0005: A volume without a copy on several drives

- **Status:** accepted
- **Changed to:** always `NEEDS ATTENTION`.
- **Question:** A volume that lies on several drives without a copy is lost when one of them fails.
  Does `hx disk-info` call it healthy while all its drives are?
- **Options:** always `NEEDS ATTENTION`; `HEALTHY` with a line that says so; say nothing.
- **Chosen:** `HEALTHY` with a line that says so, and `NEEDS ATTENTION` once one of the drives has a
  finding. A verdict that can never become good is soon ignored. See
  [ADR-0016](../../adrs/ADR-0016-disk-info-sources-root-and-tests.md).
- **If changed:** `assess_spread()` in `crates/hx-disk-info/src/verdict.rs`.
