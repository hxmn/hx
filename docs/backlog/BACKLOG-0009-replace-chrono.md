# BACKLOG-0009: Move off `chrono`

Found by `make audit` before 0.5.0. `chrono` is unmaintained
(RUSTSEC-2026-0543); the advisory recommends `jiff` or `time`. `hx-transfer`
uses it directly, and `nom-exif` returns its dates in it. Wait for a `nom-exif`
without it or replace that crate, then remove the exception in `deny.toml`.
