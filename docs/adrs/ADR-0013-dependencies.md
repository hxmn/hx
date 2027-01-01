# ADR-0013: Dependencies

- Status: Accepted
- Date: 2026-12-29

What hx depends on and why, a line or two each. A dependency that one feature
needs is recorded in the ADR of that feature: `plist` in ADR-0006, `blake3` and
`rayon` in ADR-0008, `smoltcp` in ADR-0009, `yamux` and `quinn` in ADR-0010,
`nom-exif` and `chrono` in ADR-0018.

- `clap` and `clap_complete`: flags, help, usage errors and completion scripts
  from one definition.
- `inquire`: the prompts and the checklist. Its `fuzzy` feature filters the
  checklist as one types.
- `indicatif`: the spinner. `unicode-width` measures paths with wide characters.
- `ratatui`: the screen of `hx shuttle`.
- `serde`, `serde_json` and `toml`: the reports, the hash cache, the messages of
  the root helper and the config file.
- `thiserror` in the domain crates and `anyhow` in the binary: typed errors with
  little code.
- `tokio` and `tokio-util`: many connections at once in `hx shuttle`.
- `rustls` and `rcgen`: the certificates of the QUIC connection.
- `tun-rs`, `rustix` and `socket2`: devices, descriptors and socket options
  without `unsafe` in hx.
- `ipnet`: address ranges.
- `tempfile`, `assert_cmd` and `predicates`: tests.

Only the features in use are turned on. `tun-rs` keeps its default ones until
the leak tests have run without them (BACKLOG-0004).

`deny.toml` allows only permissive licenses, and one version of each crate. The
exceptions are second versions that dependencies of dependencies still use; each
has its reason there. `make lint` checks both. A crate that has only a license file,
such as `nom-exif`, is checked by the text of that file, without a warning. Advisories appear without a
commit, so `make audit` checks them separately.
