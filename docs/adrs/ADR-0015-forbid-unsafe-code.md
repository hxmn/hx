# ADR-0015: Unsafe code is forbidden

- Status: Accepted
- Date: 2026-12-29
- Choice: [CHOICE-0002](../choices/done/CHOICE-0002-unsafe-code-level.md)

## Context

The lint baseline of the conventions (rule 45) sets `unsafe_code = "warn"`, so
that a module can opt in with an ADR (rule 48). hx has set it to `forbid` from
the start.

## Decision

hx keeps `unsafe_code = "forbid"`. It deletes files and needs nothing that safe
Rust and its dependencies do not offer.

## Consequences

- No module can opt in. The first one that needs unsafe code changes the level
  to `warn` in the ADR that rule 48 asks for.
