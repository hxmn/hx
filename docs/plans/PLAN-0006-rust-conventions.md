# PLAN-0006 Rust conventions: plan

| | |
|---|---|
| Status | Implemented in the commits that follow this plan |
| Date | 2026-12-27 |
| Delivers | Code that follows `docs/CONVENTIONS.md`; nothing a user can see changes |

## 1. Goal

**PLAN-0006.** The code follows one set of conventions for names and comments, and
everything that is not code has one place.

## 2. Where the code stood

Found by a syntax-tree walk over all Rust files:

- Names were short already: one variant and one function had four words where
  three do.
- The same thing had several names: `discover` and `scan`, `ScanWarning` and
  `Warning`, `opts` and `options`, `newest` and `last_modified`,
  `NEVER_DESCEND` and `NEVER_ENTER`.
- Different things shared a name: two `Mode`, three `State`, three `Event`,
  two `Step`, two `Kind`.
- Clipped words in fields and parameters: `ctx`, `meta`, `buf`, `ino`, `repo`.
- Functions named like values did I/O or had effects: `git_status()`,
  `dir_size()`, `fast_path()`, `event()`, `look()`.
- About 260 lines of inline comments, and 280 lines of doc comments on private
  items.

## 3. Decisions

- The rules are in `docs/CONVENTIONS.md`, as given by the owner. `AGENTS.md`
  points there.
- "Public" is read as `pub` in any form, also inside the binary crate. A `//!`
  comment stays only in a module that is `pub` itself, and in a crate root.
- `dir`, `config`, `args` and similar are established: the standard library
  uses them. The complete list is in `docs/TERMS.md`.
- Tests follow the same rules as other code.
- Facts about git, ssh, macOS and Linux that comments used to hold move to
  `docs/specs`. Reasons that were in no ADR are added to the ADR they belong
  to.
- A comment that stays has one line and names the file with the reason.

## 4. What must not change

- Flags, help texts, output, exit codes and JSON reports.
- Config keys, the hash cache file, `state.json`, the messages between hx and
  the root helper, and the protocol between hx and the server helper. Where a
  Rust name changes, the external name is pinned.

The end-to-end tests cover the first group. Tests that pin the keys of the
hash cache and of `state.json` cover the second.

## 5. Order

One commit for the documents, then one for each crate with its command in
`crates/hx`, then the shared parts of `crates/hx`. `make check` passes on each.

## 6. Out of scope

- A lint that enforces the conventions in `make check`.
- Shell and Python files below `tests/net`.
