# BACKLOG-0004: Turn off the default features of `tun-rs`

Found while applying rule 56 of `docs/CONVENTIONS.md`. hx compiles with
`default-features = false`, which removes `netconfig-rs` and what it needs, and
two exceptions in `deny.toml`. On Linux `tun-rs` then sets the address of the
device through other system calls. That code runs as root, so change it together
with a run of `make test-net`.
