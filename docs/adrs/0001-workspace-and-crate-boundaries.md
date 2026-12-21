# ADR-0001: Cargo workspace with one crate per command domain

- Status: Accepted; rule 2 amended by ADR-0009
- Date: 2026-11-30

## Context

hx will grow many commands. Each command has domain logic (what to find, what
to change) and terminal concerns (flags, tables, prompts). If both live in one
crate, every command drags in every other command's dependencies, the logic
cannot be tested without a terminal, and the crate becomes too large to hold in
one's head.

## Decision

hx is a Cargo workspace under `crates/`:

| Crate | Kind | Owns | May depend on |
|-------|------|------|---------------|
| `hx` | binary | clap definitions, dispatch, rendering, prompts, progress, exit codes, the root config struct | every other crate |
| `hx-core` | library | helpers shared by commands: human-readable formatting, config file discovery and loading | external crates only |
| `hx-<command>` (first: `hx-clean`) | library | one command's domain logic and its config section type | external crates only |

Rules that follow from this:

1. Domain crates do no terminal I/O: no `println!`, no prompts, no progress
   bars, no reading of `std::env::args`. They take plain values and return
   plain values.
2. Domain crates do not depend on each other or on `hx-core`. If two commands
   need the same helper, it moves to `hx-core`.
3. Each domain crate defines its own config section as a `serde` type. The `hx`
   binary assembles the sections into one root `Config`.
4. Inside a crate, one module per responsibility. A file that passes roughly
   300 lines is a signal to split it.
5. Shared settings (`version`, `edition`, lints, dependency versions) live in
   the root `Cargo.toml` and are inherited with `workspace = true`.
6. Crates are not published (`publish = false`). The binary embeds files from
   the workspace root, which a crates.io package could not contain.

## Consequences

- A new command is a new `hx-<command>` crate plus a `commands/<command>/`
  module in `hx`; existing crates are untouched.
- Domain logic is covered by fast unit tests on temp directories; the binary
  needs only thin end-to-end tests.
- There is some glue in `hx` to turn flags and config into domain values. That
  is the intended place for it.
- Publishing to crates.io later would require moving the embedded files inside
  the `hx` crate; that would be a new ADR.

## Alternatives considered

- Single crate with modules: simplest today, but does not enforce the "no
  terminal I/O in logic" rule and scales poorly with many commands.
- One crate per layer (`cli`, `domain`, `infra`): groups unrelated commands
  together and makes each layer crate grow without bound.
