# BACKLOG-0002: Some OS errors are printed twice

Found in PLAN-0002, "Open points". `hx clean /missing --dry-run` ends in
`No such file or directory (os error 2): No such file or directory (os error 2)`.

`ScanError::InvalidRoot` in `hx-clean` and `hx-pull`, and `ConfigError::Read`
in `hx-core`, put `{source}` in their message and also report it as their
source. `main` prints the whole chain.
