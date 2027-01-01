# End-to-end scenarios

What the end-to-end tests set up, do and expect, one file for each command.
The names in the tables are the names of the test functions, so
`cargo test -p hx <name>` runs one.

| File | Tests |
|------|-------|
| [SCENARIO-0001-hx.md](SCENARIO-0001-hx.md) | `crates/hx/tests/e2e/scenario_0001_hx.rs` |
| [SCENARIO-0002-clean.md](SCENARIO-0002-clean.md) | `crates/hx/tests/e2e/scenario_0002_clean.rs` |
| [SCENARIO-0003-mac-clean.md](SCENARIO-0003-mac-clean.md) | `crates/hx/tests/e2e/scenario_0003_mac_clean.rs` |
| [SCENARIO-0004-dedup.md](SCENARIO-0004-dedup.md) | `crates/hx/tests/e2e/scenario_0004_dedup.rs` |
| [SCENARIO-0005-pull.md](SCENARIO-0005-pull.md) | `crates/hx/tests/e2e/scenario_0005_pull.rs` |
| [SCENARIO-0006-shuttle.md](SCENARIO-0006-shuttle.md) | `crates/hx/tests/e2e/scenario_0006_shuttle.rs`, `crates/hx-shuttle/tests/e2e/scenario_0006_tunnel.rs`, `tests/net/leaks.py` |
| [SCENARIO-0007-disk-info.md](SCENARIO-0007-disk-info.md) | `crates/hx/tests/e2e/scenario_0007_disk_info.rs` |
| [SCENARIO-0008-clone.md](SCENARIO-0008-clone.md) | `crates/hx/tests/e2e/scenario_0008_clone.rs` |
| [SCENARIO-0009-copy-move.md](SCENARIO-0009-copy-move.md) | `crates/hx/tests/e2e/scenario_0009_copy_move.rs` |

Every test runs hx with an empty config directory and changes only
temporary directories. The prompt needs a terminal and is covered by unit
tests with a scripted prompter.
