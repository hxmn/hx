# CHOICE-0004: `hx disk-info` when sudo cannot ask

- **Status:** accepted
- **Changed to:** go on without root and print a warning.
- **Question:** Outside a terminal, sudo cannot ask for a password. Should hx show what it can, or
  stop?
- **Options:** go on without root and print a warning; exit 2 and name `--no-sudo`.
- **Chosen:** exit 2, as every hx command that would have to ask. A script never takes a partial
  report for a full one. See [ADR-0016](../../adrs/ADR-0016-disk-info-sources-root-and-tests.md).
- **If changed:** replace the usage error in `crates/hx/src/commands/disk_info/root.rs`.
