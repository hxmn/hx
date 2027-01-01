# AGENTS.md

Guidance for AI coding agents working in this repository. For what hx does
from a user's point of view, see `README.md` and `hx --agents-help`.

## Project

hx (Hyper eXperience) is a Rust CLI that automates routine
developer-environment tasks. `hx clean` finds and deletes regenerable build
and dependency directories, or files with only zero bytes. `hx mac-clean`
finds and deletes leftovers of uninstalled apps and stale files in a macOS home directory. `hx dedup`
deletes files whose content already exists in another directory, or a second
time in the same one, or replaces them with links. `hx copy` and `hx move` work like `cp` and `mv` and can sort files
by date. `hx pull` fetches git repositories and fast-forwards their
branches. `hx clone` clones every repository of a GitHub or GitLab profile.
`hx disk-info` shows the layers, the drive and the health of a disk
and can test it. `hx shuttle` sends all TCP and DNS through an SSH server and
blocks every other way out.
More commands will follow, each built the same way.

- Rust at the version `rust-toolchain.toml` pins, edition 2024, Cargo workspace (resolver 3).
- `unsafe` is forbidden workspace-wide.
- Linux and macOS are supported; Windows is not promised.

## Commands

```bash
make setup                          # install what development needs, once
make check                          # the gate: format, lints, docs, all tests
make format                         # format before committing
make test                           # unit tests only
make e2e                            # end-to-end tests that need no VM
make audit                          # published vulnerabilities; run it before a release
make run ARGS="clean --dry-run"     # run the debug build
make test-net                       # leak tests of hx shuttle in Linux VMs (Lima)
make                                # list every target
```

`make check` must pass with no warnings at all, including Cargo's
unused-dependency warnings, before every commit. The checks run locally only:
there is no CI (ADR-0012).

## Layout

```
crates/hx/          binary: clap types, dispatch, rendering, prompts, exit codes
  src/cli.rs          every flag and subcommand
  src/main.rs         meta flags first, then config, then the command
  src/config.rs       root Config assembled from each command's section
  src/meta/           --changelog, --full-changelog, --agents-help
  src/commands/<cmd>/ one module per command (clean: mod, render, report, zero;
                      mac_clean: mod, dirs, render, report;
                      dedup: mod, ask, dirs, render, report;
                      transfer: mod, render, report, for copy and move;
                      pull: mod, render, report;
                      clone: mod, render, report;
                      disk_info: mod, choose, root, render, report;
                      shuttle: mod, live, plain, tui, hidden)
  src/ui/             shared by commands: mode table, prompts, spinner, text, paint
  agents-help/        Markdown reference for agents, embedded in the binary
  tests/e2e/          end-to-end tests, one module per file in docs/scenarios/
crates/hx-core/     shared helpers: human-readable formatting, config loading, comparing files,
                    running git
crates/hx-clean/    domain logic of hx clean: rules, scan, filter, git guard, measure, delete,
                    zero files
crates/hx-mac-clean/ domain logic of hx mac-clean: locations, installed apps, scan, delete
crates/hx-dedup/    domain logic of hx dedup: walk, hash, hash cache, find, single, apply
crates/hx-transfer/ domain logic of hx copy and hx move: dates, formats, plan, carry
crates/hx-pull/     domain logic of hx pull: scan, git, pull
crates/hx-clone/    domain logic of hx clone: profile, token, api, list, clone
crates/hx-disk-info/ domain logic of hx disk-info: layers, SMART, tests, verdict;
                    inspect.rs is what runs as root
crates/hx-shuttle/  domain logic of hx shuttle: ssh, QUIC, streams, netstack,
                    watchdog
crates/hx-shuttle-root/ all of hx shuttle that runs as root: policy, packet
                    filter, routes, DNS, undoing them
tests/net/          leak tests of hx shuttle, run in VMs by scripts/test_net.py
scripts/            what the Makefile calls: uv scripts for Python 3.15
docs/CONVENTIONS.md the engineering rules, copied from hxmn/conventions
docs/TERMS.md       the words hx uses, one for each thing
docs/adrs/          architecture decision records
docs/backlog/       tasks found on the way and not done yet
docs/choices/       questions answered without the owner; apply the changed ones first
docs/plans/         plans and handoffs, one per feature
docs/scenarios/     what the end-to-end tests cover, one file per command
docs/specs/         facts about git, ssh, macOS and Linux; formats and protocols
CHANGELOG.md        Keep a Changelog; embedded in the binary
clippy.toml         where clippy allows unwrap and panic: in tests
deny.toml           what make lint allows as a dependency (ADR-0013)
LICENSE-MIT, LICENSE-APACHE   dual license (MIT OR Apache-2.0)
```

## Conventions

Read `docs/CONVENTIONS.md` before you change anything here. For Rust code, in
short:

- One thing has one name, defined in `docs/TERMS.md`. Add a new term there
  first.
- Names have one to three words. A function that does I/O or has an effect
  starts with a verb.
- No comments that explain code, in tests neither. Doc comments only on `pub`
  items. A reason goes to an ADR and a fact about another program to
  `docs/specs`; the code may link to it in one line.
- Every `pub` item has a doc comment, and a fallible function an `# Errors`
  section. The lints are in `[workspace.lints]`; suppress one only with
  `#[expect(..., reason = "...")]` on the smallest item.
- Pin names that others read (`#[serde(rename = "...")]`,
  `#[arg(long = "...")]`) when the Rust name changes.

## Architecture rules

These come from `docs/adrs/ADR-0001-workspace-and-crate-boundaries.md`, amended
by ADR-0009.

- Domain crates (`hx-<command>`, `hx-core`) do no terminal I/O: no
  `println!`, `eprintln!`, prompts or progress bars. They take and return
  plain values. All output lives in `crates/hx`.
- Domain crates do not depend on each other. A helper two commands need
  moves to `hx-core`. One exception: `hx-shuttle` depends on
  `hx-shuttle-root`, which is separate so that its `Cargo.toml` shows what
  can run as root. Keep that list short.
- Each domain crate owns its config section as a `serde` type with
  `deny_unknown_fields`; `crates/hx/src/config.rs` assembles them.
- One module per responsibility. A file whose non-test code nears 300 lines
  should be split.
- Dependencies are declared once in `[workspace.dependencies]` and used as
  `name.workspace = true`. Add one only in the change that first uses it.

## CLI conventions

Every command must keep these; `hx --agents-help` promises them to users.

- Results go to stdout. Prompts, progress, notes and warnings go to stderr.
- Prompt only when stdin, stdout and stderr are all terminals. Otherwise a
  command that would ask exits 2 and changes nothing. One exception:
  `hx disk-info` goes on without root when sudo cannot ask (ADR-0016).
- Destructive commands have `--dry-run` and `--yes`. `hx copy` and `hx move`
  destroy nothing and do not ask (ADR-0018). `--json` prints exactly
  one JSON object on stdout and requires one of them.
- Exit codes: 0 success, 1 runtime failure, 2 invalid invocation (raise with
  `cli::usage_error` so it looks like a clap error), 130 interrupted.
- Help for people is clap's `--help`; help for agents is the hand-written
  Markdown in `crates/hx/agents-help/`.

## Adding or changing a flag or command

1. Update `crates/hx/src/cli.rs`.
2. Document it in `crates/hx/agents-help/` (`overview.md` for global flags
   and the command list, `<command>.md` for the command). Unit tests in
   `src/meta/agents_help.rs` fail when a long flag, command, built-in
   `hx clean` rule, `hx mac-clean` kind, location or protected prefix, or
   `hx dedup` mode, `hx copy` token or report name, `hx pull` status or reason, `hx clone` status, or `hx disk-info` verdict or report name is missing from those files.
3. For a new command: a new `crates/hx-<command>` crate, a
   `crates/hx/src/commands/<command>/` module, a `Topic` in
   `meta/agents_help.rs`, and a config section if it is configurable.
4. Add the end-to-end tests to `docs/scenarios/SCENARIO-<number>-<command>.md`.
5. Write an ADR in `docs/adrs/` for any decision with real alternatives, and
   a plan in `docs/plans/` for a new feature. `docs/CONVENTIONS.md`, rules 30
   to 39, says how documents are named and numbered.

## Testing

- Domain logic gets unit tests on temporary directories (`tempfile`);
  `crates/hx/tests/e2e/` holds thin end-to-end tests. A new module needs a
  `mod` line in its `main.rs`: an undeclared one is silently skipped.
- Never run a deleting `hx clean` (without `--dry-run`) outside a directory
  you created with `tempfile` or `mktemp -d`. It deletes permanently, and the
  machine you run on holds real projects.
- Never run `hx mac-clean` on a real home directory. Always pass `--home` and
  `--apps` with directories you created with `tempfile` or `mktemp -d`. It
  deletes permanently, and on a Mac a run without them works on the owner's
  own `~/Library`.
- Never run `hx dedup` without `--dry-run` on directories you did not create
  with `tempfile` or `mktemp -d`, and always set `XDG_CACHE_HOME` to such a
  directory: it deletes permanently, and otherwise writes its hash cache to
  the real `~/.cache/hx`.
- Run `hx move` only on files in directories you created with `tempfile` or
  `mktemp -d`, and `hx copy` only into such directories.
- Never run `hx pull` on repositories you did not create with `tempfile` or
  `mktemp -d`: it moves the owner's branches.
- Run `hx clone` only into directories you created with `tempfile` or
  `mktemp -d`, and on real profiles only if they are small.
- Do not run `hx disk-info --allow-full-test` on a real drive unless the owner
  asks for it. It only reads, but keeps the drive busy for hours.
- Never run `hx shuttle` without `--dry-run` on the owner's machine unless
  they ask for it. It cuts the network, including the agent's own. Use the
  VMs of `make test-net`. Run it after any change to the filter, the routes,
  the DNS settings, or the way they are undone.
- Do not change process environment variables in tests (`set_var` is
  `unsafe` in edition 2024). Pass values as arguments, or set them on the
  child process in `assert_cmd` tests.
- End-to-end tests go through a helper that points `XDG_CONFIG_HOME` at an
  empty temp directory and removes `HX_CONFIG`, so a real config never leaks
  in. The `hx dedup` helper also points `XDG_CACHE_HOME` at a temp directory.
- Tests that need git return early when `git` is not installed. File sizes
  depend on the filesystem: compare sizes, never assert exact byte counts.
  (`hx dedup` reports file lengths, not disk usage; those are exact.)
- The interactive prompt cannot be driven by `assert_cmd`. Test its logic
  through the `Prompter` trait with a scripted fake.

## Commits and releases

- One logical change per commit, each passing `make check` on its own.
- Keep history linear. Push after each milestone and when the work is done.
- Conventional Commits: `feat(clean): …`, `fix(cli): …`, `docs: …`,
  `build: …`, `chore: …`. Scopes in use: `cli`, `core`, `clean`,
  `mac-clean`, `dedup`, `transfer`, `pull`, `clone`, `disk-info`, `shuttle`.
- User-visible changes get a line under `## [Unreleased]` in `CHANGELOG.md`.
- A release is the last commit, `release: hx X.Y.Z`, containing only the
  version in the root `Cargo.toml`, the new `CHANGELOG.md` section and
  `Cargo.lock`. A test fails if the version has no changelog section.
- Publishing a release, only when the owner asks: once the release commit is on
  `origin/main` and `make audit` passes, run `make dist` on it. On Linux it
  builds the archives for x86_64 and aarch64 Linux (glibc 2.35+, and static
  musl), on a Mac those for macOS, into `target/dist/vX.Y.Z`:
  `hx-vX.Y.Z-<target>.tar.gz`, a `.sha256` file for each, `SHA256SUMS` and the
  version's `CHANGELOG.md` section as `notes.md`. Run the binaries, tag the
  commit `vX.Y.Z`, push the tag, and publish with `gh release create vX.Y.Z
  --verify-tag --title "hx X.Y.Z" --notes-file notes.md` and the other files.
  If archives are built on two machines, `SHA256SUMS` must list them all. The
  Homebrew formula in `hxmn/homebrew-tap` depends on these archive and checksum
  names and needs the one for macOS on Apple silicon.
