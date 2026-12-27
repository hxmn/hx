# End-to-end scenarios

What the end-to-end tests set up, do and expect, one file for each command.
The names in the tables are the names of the test functions, so
`cargo test -p hx <name>` runs one.

| File | Tests |
|------|-------|
| [hx.md](hx.md) | `crates/hx/tests/meta.rs` |
| [clean.md](clean.md) | `crates/hx/tests/clean.rs` |
| [mac-clean.md](mac-clean.md) | `crates/hx/tests/mac_clean.rs` |
| [dedup.md](dedup.md) | `crates/hx/tests/dedup.rs` |
| [pull.md](pull.md) | `crates/hx/tests/pull.rs` |
| [shuttle.md](shuttle.md) | `crates/hx/tests/shuttle.rs`, `crates/hx-shuttle/tests/tunnel.rs`, `tests/net/leaks.py` |

Every test runs hx with an empty config directory and works only inside
temporary directories. The prompt needs a terminal and is covered by unit
tests with a scripted prompter.
