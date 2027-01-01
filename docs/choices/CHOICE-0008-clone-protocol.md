# CHOICE-0008: HTTPS or SSH in `hx clone`

- **Status:** pending
- **Question:** A forge offers an HTTPS and an SSH address for each repository. Which one does
  `hx clone` use?
- **Options:** HTTPS, with a flag for SSH; SSH, with a flag for HTTPS; whatever `gh` is set to.
- **Chosen:** HTTPS, with `--ssh`. It works for the public repositories of anybody, without an
  account or a key. See [ADR-0017](../adrs/ADR-0017-clone-listing-and-safety.md).
- **If changed:** `ssh` in `CloneArgs` in `crates/hx/src/cli.rs`, and where
  `crates/hx/src/commands/clone/mod.rs` reads it.
