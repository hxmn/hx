# Changelog

All notable changes to hx are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and hx uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.0] - 2026-11-30

### Added

- `hx clean` finds directories that tools can regenerate (`target`,
  `node_modules`, `.venv`, `build` and others from 19 built-in rules across
  Rust, Java, JavaScript, Python, Go, PHP, Zig, C/C++, .NET, Swift, Elixir,
  Haskell, Terraform, Dart, OCaml and direnv), shows each one's size and how
  long ago its project was last modified, and deletes the ones you confirm.
- A directory is offered only when a marker file confirms what it is and git
  tracks no file inside it. Symlinks are never followed. Deletion is
  permanent.
- `hx clean` asks before deleting: delete everything listed, edit the
  selection in a checklist where every row starts ticked, or cancel.
- `hx clean PATH...` scans the given directories instead of the current one.
- `--older-than <AGE>` keeps only projects not modified for at least AGE
  (`30d`, `8w`, `6m`, `1y`).
- `--dry-run` lists without deleting; `--yes` deletes without asking.
- `--json` prints a machine-readable report, together with `--dry-run` or
  `--yes`.
- `--hidden` also searches inside hidden directories.
- A config file (`~/.config/hx/config.toml`, `--config` or `HX_CONFIG`) can
  turn built-in rules off and add your own.
- `hx --version`, `hx --help`, `hx --agents-help` (a reference for AI
  agents), `hx --changelog` and `hx --full-changelog`.
