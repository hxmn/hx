# PLAN-0001 `hx clean`: implementation plan and handoff

| | |
|---|---|
| Status | Ready for implementation |
| Date | 2026-11-30 |
| Delivers | hx 0.1.0: the workspace, the meta flags, and `hx clean` |
| Decisions | [ADR-0001](../../adrs/ADR-0001-workspace-and-crate-boundaries.md) to [ADR-0005](../../adrs/ADR-0005-clean-interaction-and-deletion.md) |
| Toolchain | Rust 1.100 stable, edition 2024 |

## 1. Goal

hx (Hyper eXperience) is a CLI that automates routine developer-environment
tasks. This plan delivers its first command and the foundations every later
command will reuse.

**PLAN-0001.** When I run `hx clean`, it walks the directories, finds directories
that are easy to regenerate (`.venv`, `target` and so on), shows their sizes
and when each project was last modified, and asks me before removing them. It
can be limited to stale projects by last-modification date.

**Requirements that apply to every command:**

1. Split big modules into crates.
2. Separate code into modules.
3. Plans go in `docs/plans/`.
4. ADRs go in `docs/adrs/`.
5. `hx --version`
6. `hx --changelog`
7. `hx --full-changelog`
8. `hx --help` for humans.
9. `hx --agents-help` for AI agents.

What the finished command looks like:

```
$ hx clean ~/sources
      SIZE  ARTIFACT      MODIFIED      PROJECT
  12.4 GiB  target        8 months ago  ~/sources/foo
   3.1 GiB  node_modules  1 year ago    ~/sources/web-app
   1.9 GiB  .venv         2 days ago    ~/sources/ml-exp

Found 3 directories in 3 projects (17.4 GiB).
Delete all 3 directories (17.4 GiB)? [y]es / [e]dit selection / [N]o: e
? Select directories to delete
> [x]   12.4 GiB  target        8 months ago  ~/sources/foo
  [x]    3.1 GiB  node_modules  1 year ago    ~/sources/web-app
  [ ]    1.9 GiB  .venv         2 days ago    ~/sources/ml-exp
Delete 2 directories (15.5 GiB)? [y/N]: y
Deleted 2 directories (15.5 GiB).
```

## 2. How to work from this document

Section 3 lists what is already decided. Section 4 is the behaviour contract.
Section 5 is the work, as an ordered list of steps; each step is one commit.
The appendices hold reference code and text.

Rules for the implementer:

1. **Do the steps in order, one commit per step,** using the commit message
   given. Each commit must pass the gate in section 5.0 on its own. Do not
   push, tag, or open a pull request.
2. **Decisions in section 3 are settled.** Do not reopen them or pick a
   different library. If something in this plan cannot work as written, make
   the smallest change that keeps the behaviour in section 4, and list it in
   your final report. If the change would alter what users see (flags, output
   text, exit codes) or what gets deleted, stop and ask instead.
3. **Build only what is specified.** No extra flags, config keys, colours,
   dependencies or abstractions. Ideas go in your final report under
   "follow-ups". Section 7 lists things that were considered and left out.
4. **Never run a deleting `hx clean` outside a temporary directory.** During
   development, `hx clean` without `--dry-run` may only be pointed at a
   directory you created under `mktemp -d` or `tempfile`. This tool deletes
   directories permanently, and the machine you are working on holds the
   owner's real projects.
5. **Use the reference code in the appendices as given.** It was compiled and
   tested against the toolchain and crate versions named here. Rewriting it
   from memory reintroduces the mistakes it avoids. Wrapping it, naming things
   differently where this plan gives no name, and adding tests is fine.
6. **Keep the terminal out of the libraries.** `hx-core` and `hx-clean`
   contain no `println!`, `eprintln!`, prompts or progress bars (ADR-0001).
7. **Add each dependency, and each item in the `hx` binary, in the step that
   first uses it.** Cargo 1.100 warns about unused dependencies, the compiler
   warns about unused functions and types in a binary crate, and the gate
   requires a warning-free build.
8. **Tests must not change process environment variables.** `std::env::set_var`
   is `unsafe` in edition 2024 and the workspace forbids `unsafe`. Test pure
   functions that take the values as arguments, or set variables on the child
   process in `assert_cmd` tests.

When you finish, report: the list of commits, the output of the gate on the
last commit, the output of the acceptance script in section 6, any deviation
from this plan with the reason, and follow-up ideas.

## 3. Decisions already made

| Topic | Decision | Record |
|-------|----------|--------|
| Structure | Cargo workspace: `hx` (binary), `hx-core` (shared), `hx-clean` (domain). Domain crates do no terminal I/O. | ADR-0001 |
| Version and changelog | One workspace version; `CHANGELOG.md` embedded; `--changelog` is the running version's section, `--full-changelog` is the whole file. | ADR-0002 |
| Agent help | Single flag `--agents-help`, Markdown, hand-written, embedded, guarded by tests. | ADR-0003 |
| Scan scope | Current directory, or the `PATH` arguments. | ADR-0005 |
| What is an artifact | Directory name plus marker file, from a built-in rule table that config can extend or trim. | ADR-0004 |
| Safety guard | Marker must match, and git must track nothing inside. Symlinks are never followed. Hidden directories are skipped unless `--hidden`. | ADR-0004 |
| Staleness | Newest modification time of the project's own files. Filter: `--older-than <AGE>`. | ADR-0005 |
| Confirmation | Everything selected by default; the user may switch to a checklist to untick some. | ADR-0005 |
| Deletion | Permanent. No trash. | ADR-0005 |
| Non-interactive | `--dry-run`, `--yes`, `--json`. No prompt unless all three standard streams are terminals. | ADR-0003, ADR-0005 |

Libraries (versions verified to build together on 2026-11-30):

| Crate | Version | Used for |
|-------|---------|----------|
| `clap` | `4.6`, features `derive`, `env` | argument parsing |
| `inquire` | `0.9` | checklist prompt |
| `indicatif` | `0.18` | spinners |
| `rayon` | `1.12` | parallel size and git checks |
| `serde` | `1`, feature `derive` | config and JSON types |
| `toml` | `1.2` | config parsing |
| `serde_json` | `1` | JSON report |
| `thiserror` | `2` | error types in libraries |
| `anyhow` | `1` | error handling in the binary |
| `assert_cmd` `2.2`, `predicates` `3.1`, `tempfile` `3.27` | | tests |

## 4. Behaviour contract

### 4.1 Command line

```
hx --version | --help | --agents-help | --changelog | --full-changelog
hx [--config <FILE>] clean [PATH]... [--older-than <AGE>] [--hidden]
                           [--dry-run | --yes] [--json]
```

| Flag | Behaviour |
|------|-----------|
| `--version`, `-V` | Prints `hx <version>`. |
| `--help`, `-h` | clap help. Works on `hx` and on `hx clean`. |
| `--agents-help` | Global. `hx --agents-help` prints the overview followed by every command section. `hx clean --agents-help` prints only the clean section. |
| `--changelog` | Prints the changelog section for the running version; falls back to the `Unreleased` section. Conflicts with `--full-changelog`. |
| `--full-changelog` | Prints the whole `CHANGELOG.md`. |
| `--config <FILE>` | Global. Also read from the `HX_CONFIG` environment variable. |
| `PATH...` | Directories to scan. Default: the current directory. |
| `--older-than <AGE>` | Keep only projects last modified at least AGE ago. |
| `--dry-run`, `-n` | List only. Conflicts with `--yes`. |
| `--yes`, `-y` | Delete everything listed without asking. |
| `--json` | One JSON object on stdout instead of the table. Requires `--dry-run` or `--yes`. |
| `--hidden` | Also enter hidden directories. |

Order of evaluation in `main`: `--agents-help`, then `--changelog`, then
`--full-changelog`, then the command. With no arguments at all clap prints
help and exits 2. With flags but no command (for example only `--config x`),
print help and exit 2.

### 4.2 Pipeline of `hx clean`

1. **Resolve the mode** from the flags and from whether stdin, stdout and
   stderr are all terminals (`std::io::IsTerminal`):

   | `--dry-run` | `--yes` | `--json` | all terminals | Result |
   |---|---|---|---|---|
   | yes | | any | any | dry run |
   | | yes | any | any | delete all |
   | | | yes | any | usage error: `--json requires --dry-run or --yes` |
   | | | | no | usage error: `not running in a terminal: pass --dry-run to list or --yes to delete without asking` |
   | | | | yes | interactive |

   Usage errors are raised through clap so they look like every other usage
   error and exit with code 2 (Appendix A, `usage_error`).
2. **Build the rule set** from the built-in table and the `[clean]` config
   section (4.7). An invalid config is a runtime failure (exit 1).
3. **Discover** candidates under the roots (Appendix B). A root that does not
   exist or is not a directory is a runtime failure (exit 1) before anything
   else happens.
4. **Filter by age** if `--older-than` was given. This comes before the
   expensive steps.
5. **Git guard**: drop candidates that contain git-tracked files (4.4).
6. **Measure** the size of each remaining candidate.
7. **Sort** by size, largest first; ties by path ascending.
8. **Report** (4.3 or 4.6), then **select** according to the mode (4.5),
   then **delete** the selection in the sorted order, continuing after a
   failure.

### 4.3 Human output

Standard output carries the table and the summary lines. Standard error
carries notes, warnings, errors, prompts and spinners.

Table: one header line, one line per artifact, then an empty line. The same
row strings are reused as the checklist entries.

```
      SIZE  ARTIFACT      MODIFIED    PROJECT
   1.5 KiB  node_modules  1 year ago  web
     512 B  target        today       api
```

- Row format: `format!("{size:>10}  {dir:<aw$}  {modified:<mw$}  {project}")`.
  `aw` and `mw` are the longest value in that column, header included. The
  header uses the same format with `SIZE`, `ARTIFACT`, `MODIFIED`, `PROJECT`.
- `size`: `hx_core::human::format_size`.
- `dir`: the artifact directory's name.
- `modified`: `format_age(now - last_modified)`; `unknown` when the project
  has no datable file; a time in the future counts as age zero.
- `project`: `hx_core::human::display_path` of the project directory.

Lines after the table, exact text (`N` uses `directory` for 1 and
`directories` otherwise; likewise `project`/`projects`):

| When | Stream | Text |
|------|--------|------|
| nothing left after step 5 | stdout | `Nothing to clean.` (no table is printed) |
| always, if there are rows | stdout | `Found N directories in P projects (SIZE).` |
| dry run | stdout | `Dry run: nothing deleted.` |
| user declined, cancelled, or unticked everything | stdout | `Nothing deleted.` |
| after deleting, no failures | stdout | `Deleted N directories (SIZE).` |
| after deleting, some failures | stdout | `Deleted N directories (SIZE); F failed.` |
| candidate skipped, tracked files | stderr | `note: skipped PATH: contains files tracked by git` |
| candidate skipped, git error | stderr | `note: skipped PATH: git check failed: DETAIL` |
| git binary missing | stderr | `warning: git not found; directories were not checked for tracked files` |
| unreadable directories | stderr | `warning: N directories could not be read` |
| a deletion failed | stderr | `error: cannot delete PATH: REASON` |

Notes and warnings are printed after the `Found` line (or after
`Nothing to clean.`) and before any prompt or deletion. `SIZE` in the
`Deleted` lines is the sum of the sizes of the directories that were actually
deleted. `PATH` uses `display_path`.

### 4.4 Detection, last-modified time, git guard, size

These are specified by ADR-0004 and ADR-0005 and implemented by the reference
code in Appendix B. In short:

- **Candidate**: a real directory (not a symlink) whose name is in a rule and
  for which at least one of the rule's markers exists, next to it or inside
  it. The first matching rule wins. The walk order of checks is: VCS
  directory, rule match, unmatched `node_modules`/`site-packages`, hidden,
  excluded path, otherwise descend.
- **Project**: the candidate's parent directory.
- **Last modified**: newest modification time among non-directory entries in
  the project's tree, limited to the directories the walk descends into.
- **Git guard**: see the table in ADR-0004 and `git_status` in Appendix B.
- **Size**: sum of `blocks() * 512` for the directory itself and every entry
  below it, not following symlinks; `len()` on non-Unix targets.

The built-in rules are in Appendix C.

### 4.5 Selection

- **Dry run**: nothing is selected.
- **Delete all** (`--yes`): everything listed is selected.
- **Interactive**:
  1. Print to stderr, without a newline, and read one line from stdin:
     `Delete all N directories (SIZE)? [y]es / [e]dit selection / [N]o: `
     The answer is trimmed and compared case-insensitively. `y` or `yes`
     selects everything. `e` or `edit` goes to step 2. Anything else,
     including an empty line and end of input, cancels.
  2. Show an `inquire::MultiSelect` titled `Select directories to delete`,
     with the table rows as entries, every entry ticked, page size 15. Esc
     cancels. Ctrl-C ends the program with exit code 130 and nothing deleted.
     If the user confirms with nothing ticked, that is a cancel.
  3. Print to stderr and read one line:
     `Delete N directories (SIZE)? [y/N]: ` where N and SIZE describe the
     ticked entries. `y` or `yes` deletes them; anything else cancels.

A cancel prints `Nothing deleted.` and exits 0.

### 4.6 JSON report

With `--json`, stdout carries exactly one pretty-printed JSON object followed
by a newline, and no table, summary, note or warning is printed anywhere.
Fatal errors still go to stderr with exit code 1.

```json
{
  "schema_version": 1,
  "dry_run": true,
  "roots": ["/home/u/sources"],
  "git_available": true,
  "artifacts": [
    {
      "path": "/home/u/sources/foo/target",
      "project": "/home/u/sources/foo",
      "dir": "target",
      "rule": "rust",
      "size_bytes": 13314398618,
      "last_modified_unix": 1764000000,
      "age_days": 371,
      "status": "would_delete",
      "error": null
    }
  ],
  "skipped": [
    { "path": "/home/u/sources/legacy/build", "reason": "git_tracked", "detail": null }
  ],
  "warnings": [
    { "path": "/home/u/sources/locked", "message": "Permission denied (os error 13)" }
  ],
  "summary": { "found": 1, "found_bytes": 13314398618, "deleted": 0, "deleted_bytes": 0, "failed": 0 }
}
```

| Field | Type | Meaning |
|-------|------|---------|
| `schema_version` | integer | Always `1`. |
| `dry_run` | boolean | `true` with `--dry-run`, `false` with `--yes`. |
| `roots` | string array | Canonical absolute roots that were scanned, as given after de-duplication. |
| `git_available` | boolean | `false` when the `git` binary could not be started. |
| `artifacts[].path`, `.project` | string | Absolute paths (lossy UTF-8). |
| `artifacts[].dir`, `.rule` | string | Directory name and rule name. |
| `artifacts[].size_bytes` | integer | Disk usage. |
| `artifacts[].last_modified_unix` | integer or null | Seconds since the Unix epoch; null when unknown. |
| `artifacts[].age_days` | integer or null | Whole days since last modification; null when unknown. |
| `artifacts[].status` | string | `would_delete` in a dry run; otherwise `deleted` or `failed`. |
| `artifacts[].error` | string or null | The failure message when `status` is `failed`. |
| `skipped[].reason` | string | `git_tracked` or `git_check_failed`. `detail` holds git's message for the latter. |
| `warnings[]` | objects | Directories that could not be read during the scan. |
| `summary` | object | Counts and byte totals; `found` equals `artifacts.length`. |

`artifacts` is in the sorted order of step 7. When nothing is found the
report is still printed, with an empty `artifacts` array and zeros in
`summary`.

### 4.7 Exit codes

| Code | When |
|------|------|
| 0 | Success: deleted, dry run, nothing to clean, declined or cancelled. |
| 1 | Runtime failure: unreadable or invalid config, invalid root, at least one deletion failed, changelog section missing. |
| 2 | Invalid invocation: clap errors, and the two usage errors of 4.2. |
| 130 | Ctrl-C in the checklist. |

In `main`, any `Err` is printed as `error: {err:#}` on stderr and exits 1.

### 4.8 Config file

Location: `--config FILE` or `HX_CONFIG`; otherwise
`$XDG_CONFIG_HOME/hx/config.toml` when `XDG_CONFIG_HOME` is set, non-empty
and absolute; otherwise `$HOME/.config/hx/config.toml`. A missing default
file means default settings. A missing explicitly named file is an error.
Unknown keys are errors (`deny_unknown_fields` at every level).

```toml
[clean]
disable = ["dotnet", "go"]      # built-in rule names to turn off

[[clean.rules]]                 # extra rules, checked before the built-in ones
name = "my-cache"
dirs = [".my-cache"]
markers = ["my-tool.toml"]      # next to the directory; exact name or *suffix
inner_markers = []              # directly inside the directory; exact name
```

Validation when the rule set is built (each failure is an error naming the
rule and the reason):

- every name in `disable` is a built-in rule name (the error lists the valid
  names);
- rule names are non-empty and unique among the active rules (built-in rules
  that are not disabled, plus the added ones);
- `dirs` is non-empty; each entry is non-empty, contains no `/` or `\`, is
  not `.` or `..`, and is not one of `.git`, `.hg`, `.svn`, `.jj`;
- `markers` and `inner_markers` are not both empty;
- each marker is non-empty and contains no `/` or `\`; a marker in `markers`
  may start with one `*` followed by at least one character and contains no
  other `*`; a marker in `inner_markers` contains no `*`.

## 5. Steps

### 5.0 Gate for every commit

Run from the workspace root. All three must succeed, and the build must print
no warnings, including Cargo's unused-dependency warnings.

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Commit messages follow Conventional Commits as written in each step. Commit
`Cargo.lock` together with the change that alters it.

### 5.1 Target layout

```
Cargo.toml                      workspace root
Cargo.lock
.gitignore                      /target
README.md
CHANGELOG.md
docs/adrs/                      ADR-0001 … ADR-0005
docs/plans/PLAN-0001-hx-clean.md    this file
crates/
  hx/
    Cargo.toml
    agents-help/
      overview.md
      clean.md
    src/
      main.rs                   parse, dispatch, map errors to exit codes
      cli.rs                    clap types, usage_error
      config.rs                 root Config assembled from command sections
      meta/
        mod.rs
        changelog.rs            embedded CHANGELOG.md, section lookup
        agents_help.rs          embedded agent reference
      commands/
        mod.rs
        clean/
          mod.rs                run(): the pipeline of 4.2
          render.rs             table rows and summary lines
          prompt.rs             Prompter trait, terminal prompter, select()
          report.rs             JSON report types
    tests/
      meta.rs                   end-to-end tests of the meta flags
      clean.rs                  end-to-end tests of hx clean
  hx-core/
    Cargo.toml
    src/
      lib.rs
      human.rs                  format_size, format_age, parse_age, display_path
      config.rs                 default path, generic TOML loading
  hx-clean/
    Cargo.toml
    src/
      lib.rs                    re-exports
      model.rs                  Artifact, Skipped, SkipReason, ScanWarning
      rules.rs                  Rule, RuleSet, CleanConfig, validation, matching
      builtin.rs                the built-in rule table
      scan.rs                   discover()
      measure.rs                dir_size(), measure()
      gitcheck.rs               git_status(), check_git()
      filter.rs                 retain_older_than()
      delete.rs                 delete()
```

### Step 0: commit the design documents

If `git status` shows `docs/` as untracked, commit it first, unchanged.

Commit: `docs: add ADRs and the US-01 plan`

### Step 1: workspace scaffold

Create the root `Cargo.toml`:

```toml
[workspace]
resolver = "3"
members = ["crates/*"]

[workspace.package]
version = "0.0.0"
edition = "2024"
publish = false

[workspace.lints.rust]
unsafe_code = "forbid"

[workspace.lints.clippy]
all = { level = "warn", priority = -1 }

[workspace.dependencies]
clap = { version = "4.6", features = ["derive", "env"] }
assert_cmd = "2.2"
predicates = "3.1"
```

Later steps add their dependencies to `[workspace.dependencies]` with the
versions from section 3, and crates refer to them as `name.workspace = true`.
Internal crates are added the same way when first used:
`hx-core = { path = "crates/hx-core" }`.

Create `crates/hx/Cargo.toml`:

```toml
[package]
name = "hx"
description = "Hyper eXperience: automation for routine developer-environment tasks"
version.workspace = true
edition.workspace = true
publish.workspace = true

[lints]
workspace = true

[dependencies]
clap.workspace = true

[dev-dependencies]
assert_cmd.workspace = true
predicates.workspace = true
```

Every later crate uses the same `[package]` inheritance and `[lints]` block.

Create:

- `crates/hx/src/cli.rs` with the `Cli` struct from Appendix A, reduced to
  the `#[command(...)]` attribute and an empty body (`pub struct Cli {}`).
  Leave out `after_help` until step 4, because it mentions a flag that does
  not exist yet.
- `crates/hx/src/main.rs` that parses `Cli` and returns `ExitCode::SUCCESS`.
- `.gitignore` containing `/target`.
- `CHANGELOG.md`:

  ```markdown
  # Changelog

  All notable changes to hx are documented in this file. The format follows
  [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and hx uses
  [Semantic Versioning](https://semver.org/).

  ## [Unreleased]
  ```

- `README.md`: the name, one sentence saying what hx is, and how to build
  and test (`cargo build`, `cargo test --workspace`).
- `crates/hx/tests/meta.rs` with a helper
  `fn hx() -> assert_cmd::Command { assert_cmd::Command::cargo_bin("hx").unwrap() }`.

Tests in `tests/meta.rs`:

- `version_prints_name_and_version`: `hx --version` succeeds; stdout equals
  `format!("hx {}\n", env!("CARGO_PKG_VERSION"))`.
- `help_prints_usage`: `hx --help` succeeds; stdout contains `Usage:`.
- `no_arguments_prints_help_and_exits_2`: `hx` exits 2; stderr contains
  `Usage:`.

Commit: `chore: scaffold cargo workspace and hx binary`

### Step 2: `hx-core` with human-readable helpers

Create crate `hx-core` (`thiserror` dependency) with `src/lib.rs` declaring
`pub mod human;` and `src/human.rs`:

```rust
pub fn format_size(bytes: u64) -> String;
pub fn format_age(age: std::time::Duration) -> String;
pub fn parse_age(text: &str) -> Result<std::time::Duration, ParseAgeError>;
pub fn display_path(path: &Path, cwd: Option<&Path>, home: Option<&Path>) -> String;
```

`format_size`: binary units `B`, `KiB`, `MiB`, `GiB`, `TiB`. Below 1024 print
the integer and ` B`. Otherwise pick the largest unit `u` with
`bytes >= 1024^u` (at most TiB) and print `bytes / 1024^u` with one decimal.

| Input | Output |
|-------|--------|
| 0 | `0 B` |
| 1023 | `1023 B` |
| 1024 | `1.0 KiB` |
| 1536 | `1.5 KiB` |
| 1048576 | `1.0 MiB` |
| 13314398618 | `12.4 GiB` |
| 3 × 1024⁴ | `3.0 TiB` |
| 5000 × 1024⁴ | `5000.0 TiB` |

`format_age`: let `days = age.as_secs() / 86_400`.

| Condition | Output | Examples |
|-----------|--------|----------|
| `days == 0` | `today` | 0 s, 86 399 s |
| `days < 30` | `1 day ago`, `N days ago` | 1 day, 29 days |
| `days < 365` | `1 month ago`, `N months ago` with `N = days / 30` | 30 → 1, 59 → 1, 60 → 2, 364 → 12 |
| otherwise | `1 year ago`, `N years ago` with `N = days / 365` | 365 → 1, 800 → 2 |

`parse_age`: the text must be one or more ASCII digits followed by exactly
one of `d`, `w`, `m`, `y`, meaning 1, 7, 30 and 365 days. No whitespace, no
sign, no decimals, lowercase only. Use checked arithmetic. `ParseAgeError`
displays as:
`invalid age "TEXT": expected a whole number followed by d, w, m or y, for example 30d, 8w, 6m or 1y`

| Input | Result |
|-------|--------|
| `30d` | 30 days |
| `8w` | 56 days |
| `6m` | 180 days |
| `1y` | 365 days |
| `0d` | zero |
| `` (empty), `d`, `30`, `30x`, `-1d`, `1.5d`, ` 30d`, `30D`, `99999999999999999999d` | error |

`display_path`:

| Condition (first that applies) | Output |
|--------------------------------|--------|
| `cwd` is given and `path == cwd` | `.` |
| `cwd` is given and `path` is under it | the relative path |
| `home` is given and `path == home` | `~` |
| `home` is given and `path` is under it | `~/` followed by the relative path |
| otherwise | `path.display()` |

Tests: one unit test per table above, asserting every row.

Commit: `feat(core): add human-readable size, age and path helpers`

### Step 3: `--changelog` and `--full-changelog`

- Add the `changelog` and `full_changelog` fields to `Cli` (Appendix A).
- Create `crates/hx/src/meta/mod.rs` and `meta/changelog.rs` with the
  reference code from Appendix D.1.
- In `main`: `--changelog` prints `current(CHANGELOG, env!("CARGO_PKG_VERSION"))`
  followed by a newline; if it is `None`, print
  `error: the changelog has no entry for this version` to stderr and exit 1.
  `--full-changelog` prints `CHANGELOG` as is.

Unit tests in `changelog.rs`: the `sections` test from Appendix D.1, plus:

- `embedded_changelog_has_current_entry`:
  `current(CHANGELOG, env!("CARGO_PKG_VERSION")).is_some()`.
- `released_version_has_its_own_section`: if the version is not `0.0.0`,
  `section(CHANGELOG, version).is_some()`.

Tests in `tests/meta.rs`:

- `changelog_prints_current_section`: succeeds; stdout starts with `## [`.
- `full_changelog_prints_whole_file`: succeeds; stdout starts with
  `# Changelog`.
- `changelog_flags_conflict`: both flags together exit 2.

Commit: `feat(cli): add --changelog and --full-changelog`

### Step 4: `--agents-help`

- Add the `agents_help` field and the `after_help` text to `Cli`
  (Appendix A).
- Create `crates/hx/agents-help/overview.md` from Appendix E.1, **without**
  the `--config` row and **without** the "Commands" section; both arrive in
  step 12.
- Create `meta/agents_help.rs`:

  ```rust
  const OVERVIEW: &str = include_str!("../../agents-help/overview.md");

  pub enum Topic { Overview }

  pub fn render(topic: Topic) -> String;   // Overview => OVERVIEW
  ```

- In `main`: if `agents_help` is set, print `render(..)` and exit 0. This
  check comes first.

Unit test in `agents_help.rs`:

- `overview_documents_every_global_flag`: for every argument in
  `Cli::command().get_arguments()` that has a long name, the overview
  contains `--<long>`. Use `Cli::command()` as returned and do not call
  `.build()` on it: building adds the help flags and copies global flags
  into every subcommand, which would make this test and the per-command one
  in step 12 demand flags that belong elsewhere.

Tests in `tests/meta.rs`:

- `agents_help_prints_reference`: succeeds; stdout starts with
  `# hx agent reference`.

Commit: `feat(cli): add --agents-help`

### Step 5: config file loading in `hx-core`

Add `serde` (feature `derive`), `toml` and dev-dependency `tempfile` to
`hx-core`. Create `src/config.rs` with the reference code from Appendix D.2.

Unit tests:

- `default_path_prefers_absolute_xdg`: with XDG `/x` and home `/h` the result
  is `/x/hx/config.toml`. The parameters are `Option<&OsStr>`, so pass
  `Some(OsStr::new("/x"))`.
- `default_path_ignores_empty_or_relative_xdg`: with XDG `""` or `rel`, and
  home `/h`, the result is `/h/.config/hx/config.toml`.
- `default_path_without_home_is_none`: `default_path(None, None)` is `None`,
  and so is `default_path(None, Some(""))`.
- `load_reads_explicit_file`: a temp file with `name = "a"` loads into a test
  struct `#[derive(Default, Deserialize)] #[serde(deny_unknown_fields)]
  struct T { #[serde(default)] name: String }`.
- `load_explicit_missing_file_is_error`: `ConfigError::Read`.
- `load_rejects_invalid_toml` and `load_rejects_unknown_key`:
  `ConfigError::Parse`.

Commit: `feat(core): add config file discovery and loading`

### Step 6: `hx-clean` with rules

Create crate `hx-clean` (dependencies `serde` with `derive`, `thiserror`;
dev-dependencies `toml`, `tempfile`).

`src/model.rs`:

```rust
#[derive(Debug, Clone)]
pub struct Artifact {
    pub path: PathBuf,                      // absolute path of the directory
    pub dir_name: String,
    pub rule: String,                       // name of the rule that matched
    pub project: PathBuf,                   // parent directory
    pub last_modified: Option<SystemTime>,  // of the project
    pub size_bytes: u64,                    // 0 until measured
}

#[derive(Debug, Clone)]
pub enum SkipReason { GitTracked, GitCheckFailed(String) }

#[derive(Debug, Clone)]
pub struct Skipped { pub artifact: Artifact, pub reason: SkipReason }

#[derive(Debug, Clone)]
pub struct ScanWarning { pub path: PathBuf, pub message: String }
```

`src/rules.rs`:

```rust
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub name: String,
    pub dirs: Vec<String>,
    #[serde(default)]
    pub markers: Vec<String>,
    #[serde(default)]
    pub inner_markers: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CleanConfig {
    #[serde(default)]
    pub disable: Vec<String>,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone)]
pub struct RuleSet { rules: Vec<Rule> }

impl RuleSet {
    pub fn new(rules: Vec<Rule>) -> Result<Self, RuleError>;       // validates (4.8)
    pub fn builtin() -> Self;                                      // the table of Appendix C
    pub fn from_config(config: &CleanConfig) -> Result<Self, RuleError>;
    pub fn rules(&self) -> &[Rule];
    pub fn match_dir(&self, dir_name: &str, sibling_files: &[String], dir_path: &Path)
        -> Option<&Rule>;                                          // Appendix B.1
}

pub const VCS_DIRS: &[&str] = &[".git", ".hg", ".svn", ".jj"];
```

`from_config` builds: the config's `rules` first, in file order, then the
built-in rules whose names are not in `disable`, in table order; then
validates the whole list with `new`. `RuleError` is a `thiserror` enum with
variants for an unknown name in `disable` (message lists the built-in names),
a duplicate rule name, and an invalid rule (rule name plus reason).

`src/builtin.rs`: the table of Appendix C as a `const` slice of a private
struct with `&'static str` fields, and a function turning it into
`Vec<Rule>`. `marker_matches` and `match_dir` come from Appendix B.1.

Unit tests:

- `marker_patterns`: from Appendix B.1.
- `builtin_rules_are_valid`: `RuleSet::new(builtin rules)` succeeds and
  there are 19 rules.
- `matches_sibling_marker`, `matches_inner_marker` (temp directory with
  `.venv/pyvenv.cfg`), `no_marker_no_match`, `first_rule_wins` (a `target`
  directory with both `Cargo.toml` and `pom.xml` next to it matches `rust`).
- `config_disables_builtin`, `config_rule_is_checked_first`,
  `unknown_disable_name_is_error`, `duplicate_name_is_error`.
- `invalid_rules_are_rejected`: one case per validation bullet in 4.8.
- `clean_config_parses_from_toml`: `toml::from_str::<CleanConfig>` on the
  text below yields one disabled name and one rule with empty
  `inner_markers`; the same text with an extra line `colour = true` at the
  top is an error.

  ```toml
  disable = ["dotnet"]

  [[rules]]
  name = "my-cache"
  dirs = [".my-cache"]
  markers = ["my-tool.toml"]
  ```

Commit: `feat(clean): add artifact detection rules`

### Step 7: discovery

Create `src/scan.rs` in `hx-clean` with the reference code from Appendix B.2,
and a `ScanError` (`thiserror`) in place of the `io::Error` used there:

```rust
pub enum ScanError {
    // "cannot scan {path}: {source}"
    InvalidRoot { path: PathBuf, source: std::io::Error },
    // "cannot scan {path}: not a directory"
    NotADirectory { path: PathBuf },
}
```

`Discovery` also carries the canonical, de-duplicated roots
(`pub roots: Vec<PathBuf>`) so the JSON report can print them.

Unit tests (use the `touch` helper of Appendix B.3):

- `finds_marked_dirs_only`, `last_modified_ignores_artifacts_and_vcs`,
  `overlapping_roots_and_symlinks`, `excluded_paths_are_not_entered`: from
  Appendix B.3.
- `missing_root_is_error` and `file_root_is_error`.
- `project_without_files_has_unknown_time`: a directory containing only
  `.venv/pyvenv.cfg` yields `last_modified == None`.
- `nested_project_times`: `outer/Cargo.toml` (400 days old), `outer/target/`,
  `outer/inner/package.json` (10 days old), `outer/inner/node_modules/`.
  The inner project is about 10 days old, and so is the outer one, because
  the inner files are part of the outer tree.

Commit: `feat(clean): discover artifact directories`

### Step 8: sizes

Add `rayon` to `hx-clean`. Create `src/measure.rs` with `dir_size` from
Appendix B.4 and:

```rust
pub fn measure(artifacts: &mut [Artifact]);   // par_iter_mut, sets size_bytes
```

Unit tests: `sizes` from Appendix B.4, plus `symlink_targets_are_not_counted`
(a directory holding only a symlink to a 1 MiB file outside it is smaller
than 1 MiB) and `measure_fills_sizes`.

Commit: `feat(clean): measure artifact directory sizes`

### Step 9: git guard

Create `src/gitcheck.rs` with `GitStatus`, `find_repo_root` and `git_status`
from Appendix B.5, and:

```rust
pub struct GitCheck {
    pub kept: Vec<Artifact>,
    pub skipped: Vec<Skipped>,
    pub git_missing: bool,
}

pub fn check_git(artifacts: Vec<Artifact>) -> GitCheck;
```

`check_git` computes `git_status(&artifact.project, &artifact.dir_name)` for
every artifact in parallel (`into_par_iter().map(..).collect::<Vec<_>>()`
keeps the order), then sorts each artifact by its status:

| Status | Outcome |
|--------|---------|
| `NotARepo`, `Untracked` | kept |
| `Tracked` | skipped with `SkipReason::GitTracked` |
| `Failed(detail)` | skipped with `SkipReason::GitCheckFailed(detail)` |
| `GitMissing` | kept, and `git_missing = true` |

Unit tests: `git_guard` from Appendix B.5 (it returns early when git is not
installed), and `check_git_partitions` building three artifacts (outside a
repository, untracked inside one, tracked inside one) and asserting two kept
and one skipped.

Commit: `feat(clean): skip directories that contain git-tracked files`

### Step 10: age filter

Create `src/filter.rs`:

```rust
/// True when `last_modified` is at least `min_age` before `now`.
/// Unknown times and times in the future are never old enough.
pub fn is_older_than(last_modified: Option<SystemTime>, now: SystemTime, min_age: Duration) -> bool;

pub fn retain_older_than(artifacts: &mut Vec<Artifact>, now: SystemTime, min_age: Duration);
```

Unit tests: exactly at the boundary is old enough; one second less is not;
`None` is not; a future time is not; zero `min_age` keeps everything that has
a known time.

Commit: `feat(clean): filter artifacts by project age`

### Step 11: deletion

Create `src/delete.rs`:

```rust
#[derive(Debug, thiserror::Error)]
pub enum DeleteError {
    #[error("{} is no longer a directory", .0.display())]
    NotADirectory(PathBuf),
    #[error("{source}")]
    Io { #[source] source: std::io::Error },
}

pub fn delete(artifact: &Artifact) -> Result<(), DeleteError>;
```

`delete` calls `std::fs::symlink_metadata(&artifact.path)`. An error becomes
`Io`. If the result is not a directory (this covers symlinks, because
`symlink_metadata` does not follow them) return `NotADirectory`. Otherwise
`std::fs::remove_dir_all`, mapping an error to `Io`.

Unit tests: deletes a directory with nested content and leaves its parent;
a missing path is an error; a symlink to a directory is `NotADirectory` and
the link's target still exists with its content.

Finish `src/lib.rs` so that the public items of every module are re-exported
from the crate root.

Commit: `feat(clean): delete artifact directories`

### Step 12: `hx clean` with `--dry-run` and `--yes`

Add `anyhow`, `serde` (`derive`), `hx-core` and `hx-clean` to `hx`, and
`tempfile` as a dev-dependency.

- `cli.rs`: add the `config` field, the `command` field, `Command`,
  `CleanArgs` **without `json`**, `parse_age_arg` and `usage_error`
  (Appendix A).
- `config.rs`:

  ```rust
  #[derive(Debug, Default, serde::Deserialize)]
  #[serde(deny_unknown_fields)]
  pub struct Config {
      #[serde(default)]
      pub clean: hx_clean::CleanConfig,
  }

  pub fn load(explicit: Option<&Path>) -> Result<Config, hx_core::config::ConfigError>;
  ```

- `main.rs`: the final shape from Appendix A.
- `commands/clean/render.rs`:

  ```rust
  pub struct RenderContext<'a> {
      pub now: SystemTime,
      pub cwd: Option<&'a Path>,
      pub home: Option<&'a Path>,
  }
  pub struct Table { pub header: String, pub rows: Vec<String> }

  pub fn table(artifacts: &[Artifact], ctx: &RenderContext) -> Table;
  pub fn plural(count: usize, one: &str, many: &str) -> String;   // "1 directory", "3 directories"
  pub fn found_line(artifacts: &[Artifact]) -> String;
  pub fn deleted_line(deleted: usize, bytes: u64, failed: usize) -> String;
  ```

- `commands/clean/mod.rs`: `pub fn run(args: &CleanArgs, config: &Config)
  -> anyhow::Result<ExitCode>` implementing 4.2 and 4.3.
  - In this step the mode is only dry run or delete all. Without `--dry-run`
    or `--yes`, raise the usage error
    `pass --dry-run to list or --yes to delete without asking`. Step 13
    replaces this with the terminal check and the interactive mode.
  - Put the mode decision in a pure function so it can be unit-tested.
  - Roots: `args.paths`, or the current directory when empty.
  - `ScanOptions.hidden` comes from `--hidden`. `ScanOptions.exclude` is
    `[canonical $HOME/Library]` when `cfg!(target_os = "macos")` and `HOME`
    is set and the path exists; otherwise empty.
  - `cwd` and `home` for `RenderContext` are canonicalized
    (`std::fs::canonicalize`) so that prefix comparison with the canonical
    artifact paths works. `home` comes from the `HOME` variable.
  - Take `now` once, with `SystemTime::now()`, and use the same value for
    the filter and the table.
- `agents-help/clean.md` from Appendix E.2 **without** the `--json` row,
  without `[--json]` in the synopsis, without the "JSON report" section, and
  with the workflow commands written without `--json`. In place of the
  "Outside a terminal…" paragraph write
  `One of --dry-run or --yes is required.`, which is the truth at this step;
  step 13 restores the paragraph from Appendix E.2. Add the `--config` row
  and the "Commands" section to `overview.md`.
- `meta/agents_help.rs`: add `Topic::Clean`. `Overview` now renders the
  overview, a blank line, then every command section. `Clean` renders only
  `clean.md`. `main` picks the topic from the parsed command.

Unit tests:

- `render.rs`: `table_aligns_columns` asserting the exact three lines shown
  in 4.3 for two artifacts (`node_modules`, 1536 bytes, 400 days old, project
  `<cwd>/web`; `target`, 512 bytes, modified now, project `<cwd>/api`);
  `unknown_time_is_shown_as_unknown`; `summary_lines` covering singular and
  plural forms and the failure form.
- `clean/mod.rs`: the mode function, one test per row that exists at this
  step.
- `agents_help.rs`: `clean_section_documents_every_flag` (every long flag of
  `Cli::command().find_subcommand("clean")` appears as `--<long>` in
  `clean.md`); `overview_lists_every_command` (for every subcommand, the
  overview contains `` `hx <name>` ``); `clean_section_lists_every_builtin_rule`
  (every `RuleSet::builtin()` rule name appears between backticks in
  `clean.md`).

End-to-end tests in `crates/hx/tests/clean.rs`. Every invocation goes through
a helper that sets `XDG_CONFIG_HOME` to an empty temp directory and removes
`HX_CONFIG`, so the developer's real config never leaks into tests. The
fixture, built in a fresh temp directory by a helper function:

```
fresh/Cargo.toml  fresh/src/main.rs          (modified now)
fresh/target/debug/app                       (a 64 KiB file)
stale/package.json                           (modified 400 days ago)
stale/node_modules/m/index.js
py/.venv/pyvenv.cfg
nomarker/target/file
.hidden/p/Cargo.toml  .hidden/p/target/file
```

- `dry_run_lists_candidates`: `hx clean <root> --dry-run` succeeds; stdout
  contains `target`, `node_modules`, `.venv`, `Found 3 directories in 3
  projects`, `Dry run: nothing deleted.`; does not contain `nomarker` or
  `.hidden`; all directories still exist.
- `older_than_keeps_only_stale_projects`: with `--older-than 30d --dry-run`,
  stdout contains `node_modules` and `Found 1 directory in 1 project`, and
  does not contain `fresh`.
- `yes_deletes_listed_directories`: with `--yes`, the three artifact
  directories are gone; `fresh/src/main.rs`, `stale/package.json`,
  `nomarker/target/file` and `.hidden/p/target/file` still exist; stdout
  contains `Deleted 3 directories`.
- `hidden_flag_enters_hidden_directories`: `--hidden --dry-run` reports 4.
- `no_mode_flag_is_usage_error`: no `--dry-run`/`--yes` exits 2 and nothing
  is deleted.
- `dry_run_conflicts_with_yes`: exits 2.
- `invalid_age_is_usage_error`: `--older-than 6x` exits 2.
- `missing_root_fails`: a path that does not exist exits 1; stderr contains
  `cannot scan`.
- `empty_tree_reports_nothing_to_clean`.
- `default_root_is_current_directory`: run with `.current_dir(<root>)` and no
  path; the project column shows `fresh`, `stale` and `py`.
- `config_disables_and_adds_rules`: `--config <file>` with `disable =
  ["rust"]` and a custom rule for `nomarker` (`dirs = ["target"]`,
  `markers = ["file-marker"]` after adding that file to the fixture): the
  listing contains `nomarker` and not `fresh`.
- `invalid_config_fails`: unknown key exits 1.
- `git_tracked_directories_are_skipped` (returns early when git is not
  installed): `git init`, `git add -f fresh/target/debug/app`; the dry run
  does not list `fresh`, and stderr contains `contains files tracked by git`.
- `clean_agents_help_prints_only_clean_section`: `hx clean --agents-help`
  stdout starts with `## hx clean`; `hx --agents-help` stdout contains both
  `# hx agent reference` and `## hx clean`.

Commit: `feat(cli): add hx clean with --dry-run and --yes`

### Step 13: interactive confirmation and selection

Add `inquire` to `hx`. Create `commands/clean/prompt.rs` with the reference
code from Appendix D.3: `AllChoice`, `Picked`, `Selection`, the `Prompter`
trait, `TerminalPrompter`, `parse_all_choice`, `parse_yes` and `select`.

In `clean/mod.rs`: the mode function now takes the "all terminals" boolean
and returns the interactive mode as in the table of 4.2; the usage error text
becomes the one in that table. In interactive mode call `select` with a
`TerminalPrompter` and act on the result: `Delete(indices)` deletes those
artifacts, `Cancelled` prints `Nothing deleted.` and exits 0, `Interrupted`
exits 130. Flush stdout before the first prompt.

Unit tests in `prompt.rs`, using a scripted fake `Prompter` that returns
pre-set answers and records what it was asked:

- `parse_all_choice` and `parse_yes`: `y`, `Y`, ` yes `, `e`, `EDIT`, empty,
  `n`, `maybe`.
- `yes_selects_everything`; `no_cancels`.
- `edit_then_confirm_selects_picked` (asserts that `confirm_selected` was
  called with the count and byte total of the picked entries only).
- `edit_then_decline_cancels`; `edit_with_nothing_picked_cancels` (and
  `confirm_selected` is not called); `edit_cancelled_with_esc_cancels`;
  `edit_interrupted_is_interrupted`.

End-to-end: rename `no_mode_flag_is_usage_error` to
`without_terminal_requires_a_mode_flag` and assert stderr contains
`not running in a terminal`. (`assert_cmd` never provides a terminal, so the
interactive path is covered by the unit tests above and by the manual check
in section 6.)

In `clean.md`, replace the sentence written in step 12 with the "Outside a
terminal…" paragraph from Appendix E.2.

Commit: `feat(cli): ask before deleting in hx clean`

### Step 14: spinners

Add `indicatif` to `hx`. In `clean/mod.rs` add a private helper:

```rust
fn spinner(enabled: bool, message: String) -> indicatif::ProgressBar {
    if !enabled {
        return indicatif::ProgressBar::hidden();
    }
    let bar = indicatif::ProgressBar::new_spinner();
    bar.enable_steady_tick(std::time::Duration::from_millis(100));
    bar.set_message(message);
    bar
}
```

`enabled` is true when stderr is a terminal. Show
`Scanning for projects…` around discovery, `Measuring N directories…` around
the git guard and measuring together, and `Deleting I/N: PATH` (set with
`set_message` before each deletion). Call `finish_and_clear()` on each
spinner before anything else is printed. indicatif draws on stderr.

No new tests; the existing end-to-end tests must still pass, which shows the
spinner stays out of captured output.

Commit: `feat(cli): show progress while hx clean works`

### Step 15: `--json`

Add `serde_json` to `hx` (it is also used by the tests).

- `cli.rs`: add the `json` field to `CleanArgs`.
- `commands/clean/report.rs`: `serde::Serialize` structs matching 4.6
  exactly, and a constructor that builds the report from the roots, the
  sorted artifacts, a per-artifact outcome (`would_delete`, `deleted`, or
  `failed` with a message), the skipped list, the warnings, `git_missing`
  and `now`.
- `clean/mod.rs`: add the `--json` row of the mode table. With `--json`:
  no spinner, no table, no summary, no notes or warnings; after the deletion
  phase print `serde_json::to_string_pretty(&report)?` and a newline. The
  exit code rules do not change.
- `clean.md`: add everything that step 12 left out, so the file now equals
  Appendix E.2.

Unit tests in `report.rs`: `report_serializes_expected_shape` (build a report
with one deleted, one failed and one skipped entry, serialize to
`serde_json::Value`, assert every field of 4.6 including the nulls and the
summary numbers).

End-to-end tests:

- `json_dry_run_report`: `--dry-run --json` succeeds; stdout parses as JSON;
  `schema_version == 1`; `dry_run == true`; three artifacts all with status
  `would_delete`; the first one is `fresh/target` (the largest); the set of
  `rule` values is `rust`, `node`, `python-venv` (compare as a set, because
  the two small directories can sort either way depending on the
  filesystem); `summary.found == 3`; the `.venv` entry has
  `last_modified_unix == null`; stderr is empty.
- `json_yes_report`: `--yes --json`: statuses are `deleted`,
  `summary.deleted == 3`, directories are gone.
- `json_requires_mode_flag`: `--json` alone exits 2; stderr contains
  `--json requires --dry-run or --yes`.

Commit: `feat(cli): add --json report to hx clean`

### Step 16: README

Extend `README.md`: what `hx clean` does, the three usual invocations
(interactive, `--older-than 90d`, `--dry-run`), a sentence on safety (marker
plus git guard, permanent deletion), the config example of 4.8, and pointers
to `hx --help`, `hx --agents-help` and `docs/adrs/`.

Commit: `docs: describe hx clean in the README`

### Step 17: release 0.1.0

- Root `Cargo.toml`: `version = "0.1.0"`.
- `CHANGELOG.md`: keep an empty `## [Unreleased]`, and add below it a section
  `## [0.1.0] - YYYY-MM-DD` (the date of this commit) with an `### Added`
  list: `hx clean` and what it does, each of its flags, the config file, and
  the meta flags `--version`, `--help`, `--agents-help`, `--changelog`,
  `--full-changelog`. Write for users, not for developers.
- Run `cargo build` so `Cargo.lock` picks up the new version.
- Run the gate. `released_version_has_its_own_section` now checks the new
  section, and `hx --changelog` prints it.

This commit contains only those three files.

Commit: `release: hx 0.1.0`

## 6. Acceptance

Run after step 17 and include the output in your report. It only touches a
temporary directory.

```bash
cargo build --release
HX=$PWD/target/release/hx
T=$(mktemp -d)
mkdir -p "$T/fresh/src" "$T/fresh/target/debug" "$T/stale/node_modules/m" \
         "$T/nomarker/target" "$T/py/.venv"
echo '[package]' > "$T/fresh/Cargo.toml"
echo 'fn main() {}' > "$T/fresh/src/main.rs"
head -c 1048576 /dev/urandom > "$T/fresh/target/debug/app"
echo '{}' > "$T/stale/package.json"
echo 'x' > "$T/stale/node_modules/m/index.js"
touch -d '400 days ago' "$T/stale/package.json"      # GNU touch (Linux)
echo 'x' > "$T/nomarker/target/file"
echo 'home = /usr' > "$T/py/.venv/pyvenv.cfg"

$HX --version                                  # hx 0.1.0
$HX --changelog | head -1                      # ## [0.1.0] - ...
$HX --full-changelog | head -1                 # # Changelog
$HX --agents-help | head -1                    # # hx agent reference
$HX clean --agents-help | head -1              # ## hx clean
$HX clean "$T" --dry-run                       # 3 rows; no nomarker; py shows "unknown"
$HX clean "$T" --older-than 1y --dry-run       # only stale/node_modules
$HX clean "$T" --dry-run --json | python3 -m json.tool > /dev/null && echo json-ok
$HX clean "$T" < /dev/null; echo "exit=$?"     # usage error, exit=2
$HX clean "$T" --older-than 1y --yes           # Deleted 1 directory (...)
test ! -e "$T/stale/node_modules" && test -e "$T/stale/package.json" \
  && test -e "$T/fresh/target" && test -e "$T/nomarker/target/file" && echo delete-ok
rm -rf "$T"
```

Manual check of the interactive path (for the owner, in a real terminal; the
automated tests cannot provide one). Recreate the fixture, then:

1. `hx clean "$T"`, press Enter: prints `Nothing deleted.`, everything stays.
2. `hx clean "$T"`, answer `e`: a checklist appears with all rows ticked.
   Untick one with Space, press Enter, answer `y`: only the ticked ones are
   deleted and the `Deleted` line shows their count.
3. `hx clean "$T"`, answer `e`, press Esc: `Nothing deleted.`
4. `hx clean "$T"`, answer `e`, press Ctrl-C: nothing is deleted and
   `echo $?` prints `130`.
5. `hx clean "$T"`, answer `y`: everything listed is deleted.

## 7. Out of scope

Considered and deliberately left out of this story. Do not build them now.

- Trash instead of deletion; undo.
- `--min-size`, `--sort`, `--exclude`, `--newer-than`, absolute dates.
- Configured default scan roots; scanning `$HOME` by default.
- Colours and `NO_COLOR` handling.
- Hard-link-aware "space actually freed" (pnpm, uv).
- Parallel discovery walk; staying on one filesystem.
- Rules for Node `dist`/`build`, Python `__pycache__`, Unity, Godot.
- Windows support. The code compiles there (`len()` instead of blocks) but
  is not tested or promised.
- Graceful handling of a closed stdout pipe (`hx clean -n | head`).
- Shell completions, man pages, packaging, publishing to crates.io.

Open points for the owner, not for the implementer:

- The Helix editor also installs a binary named `hx`. On machines that have
  both, one shadows the other on `PATH`.
- No licence has been chosen; `Cargo.toml` carries none.

---

## Appendix A. `hx` binary: clap types and `main`

Final shape after step 15. Earlier steps contain only the parts that step
lists. Verified: `hx --agents-help` and `hx clean --agents-help` both parse;
no arguments prints help to stderr and exits 2; conflicting flags exit 2.

`crates/hx/src/cli.rs`:

```rust
use std::path::PathBuf;
use std::time::Duration;

use clap::{Args, CommandFactory, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "hx",
    version,
    about = "Hyper eXperience: automation for routine developer-environment tasks",
    arg_required_else_help = true,
    after_help = "AI agents: run `hx --agents-help` for the machine-oriented reference."
)]
pub struct Cli {
    /// Print the changelog entry for this version and exit
    #[arg(long, conflicts_with = "full_changelog")]
    pub changelog: bool,

    /// Print the complete changelog and exit
    #[arg(long)]
    pub full_changelog: bool,

    /// Print the reference written for AI agents (Markdown) and exit
    #[arg(long, global = true)]
    pub agents_help: bool,

    /// Config file [default: $XDG_CONFIG_HOME/hx/config.toml or ~/.config/hx/config.toml]
    #[arg(long, global = true, env = "HX_CONFIG", value_name = "FILE")]
    pub config: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Find and delete regenerable build and dependency directories
    Clean(CleanArgs),
}

#[derive(Debug, Args)]
#[command(after_help = "\
Examples:
  hx clean                      scan the current directory, then ask
  hx clean ~/sources            scan another directory
  hx clean --older-than 90d     only projects untouched for 90 days
  hx clean --dry-run            list only, delete nothing

A directory is offered only if a marker file confirms what it is (for
example Cargo.toml next to target) and git tracks nothing inside it.
Deletion is permanent.")]
pub struct CleanArgs {
    /// Directories to scan [default: current directory]
    #[arg(value_name = "PATH")]
    pub paths: Vec<PathBuf>,

    /// Only projects not modified for at least AGE: a number and d, w, m or y (30d, 8w, 6m, 1y)
    #[arg(long, value_name = "AGE", value_parser = parse_age_arg)]
    pub older_than: Option<Duration>,

    /// List what would be deleted and delete nothing
    #[arg(short = 'n', long, conflicts_with = "yes")]
    pub dry_run: bool,

    /// Delete everything listed without asking
    #[arg(short = 'y', long)]
    pub yes: bool,

    /// Print one JSON report on stdout (requires --dry-run or --yes)
    #[arg(long)]
    pub json: bool,

    /// Also search inside hidden directories (names starting with a dot)
    #[arg(long)]
    pub hidden: bool,
}

fn parse_age_arg(text: &str) -> Result<Duration, String> {
    hx_core::human::parse_age(text).map_err(|err| err.to_string())
}

/// Reports an invalid combination of arguments the way clap does and exits
/// with code 2.
pub fn usage_error(message: &str) -> ! {
    Cli::command()
        .error(clap::error::ErrorKind::MissingRequiredArgument, message)
        .exit()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clap_definition_is_valid() {
        Cli::command().debug_assert();
    }
}
```

`crates/hx/src/main.rs`:

```rust
mod cli;
mod commands;
mod config;
mod meta;

use std::process::ExitCode;

use clap::{CommandFactory, Parser};

use cli::{Cli, Command};
use meta::agents_help::Topic;

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::from(1)
        }
    }
}

fn run(cli: Cli) -> anyhow::Result<ExitCode> {
    if cli.agents_help {
        let topic = match cli.command {
            Some(Command::Clean(_)) => Topic::Clean,
            None => Topic::Overview,
        };
        print!("{}", meta::agents_help::render(topic));
        return Ok(ExitCode::SUCCESS);
    }
    if cli.changelog {
        let version = env!("CARGO_PKG_VERSION");
        let entry = meta::changelog::current(meta::changelog::CHANGELOG, version)
            .ok_or_else(|| anyhow::anyhow!("the changelog has no entry for this version"))?;
        println!("{entry}");
        return Ok(ExitCode::SUCCESS);
    }
    if cli.full_changelog {
        print!("{}", meta::changelog::CHANGELOG);
        return Ok(ExitCode::SUCCESS);
    }
    let Some(command) = cli.command else {
        Cli::command().print_help()?;
        return Ok(ExitCode::from(2));
    };
    let config = config::load(cli.config.as_deref())?;
    match command {
        Command::Clean(args) => commands::clean::run(&args, &config),
    }
}
```

Before step 12 there is no `anyhow`; write the same logic with plain
`ExitCode` returns and convert to this shape in step 12.

## Appendix B. `hx-clean` reference code

All of this compiled and passed the tests shown under Rust 1.100 on
2026-11-30. The same holds for Appendix A (`cli.rs`), D.1, D.2 and D.3.
`main.rs` in Appendix A and the file contents described only in prose in
section 5 were not compiled; treat those as specification.

### B.1 Rule matching (`rules.rs`)

```rust
/// `pattern` is an exact file name, or `*suffix`.
pub fn marker_matches(pattern: &str, file_name: &str) -> bool {
    match pattern.strip_prefix('*') {
        Some(suffix) => file_name.len() > suffix.len() && file_name.ends_with(suffix),
        None => pattern == file_name,
    }
}

impl RuleSet {
    /// `sibling_files` are the names of the non-directory entries next to the
    /// candidate; `dir_path` is the candidate itself.
    pub fn match_dir(
        &self,
        dir_name: &str,
        sibling_files: &[String],
        dir_path: &Path,
    ) -> Option<&Rule> {
        self.rules.iter().find(|rule| {
            rule.dirs.iter().any(|d| d == dir_name)
                && (rule
                    .markers
                    .iter()
                    .any(|m| sibling_files.iter().any(|f| marker_matches(m, f)))
                    || rule
                        .inner_markers
                        .iter()
                        .any(|m| dir_path.join(m).symlink_metadata().is_ok()))
        })
    }
}

#[test]
fn marker_patterns() {
    assert!(marker_matches("Cargo.toml", "Cargo.toml"));
    assert!(!marker_matches("Cargo.toml", "cargo.toml"));
    assert!(marker_matches("*.csproj", "app.csproj"));
    assert!(!marker_matches("*.csproj", ".csproj"));
    assert!(!marker_matches("*.csproj", "app.csproj.bak"));
}
```

### B.2 Discovery (`scan.rs`)

```rust
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Default)]
pub struct ScanOptions {
    /// Also enter hidden directories.
    pub hidden: bool,
    /// Absolute, canonical paths that are never entered.
    pub exclude: Vec<PathBuf>,
}

#[derive(Debug, Default)]
pub struct Discovery {
    pub artifacts: Vec<Artifact>,
    pub warnings: Vec<ScanWarning>,
}

/// Installed-package trees: never entered when no rule matched them.
const NEVER_DESCEND: &[&str] = &["node_modules", "site-packages"];

struct Walker<'a> {
    rules: &'a RuleSet,
    opts: &'a ScanOptions,
    out: Discovery,
}

impl Walker<'_> {
    /// Returns the newest file modification time in `dir`'s tree, counting
    /// only directories this walk descends into.
    fn walk(&mut self, dir: &Path) -> Option<SystemTime> {
        let read = match fs::read_dir(dir) {
            Ok(read) => read,
            Err(err) => {
                self.warn(dir, &err);
                return None;
            }
        };

        let mut subdirs: Vec<(String, PathBuf)> = Vec::new();
        let mut file_names: Vec<String> = Vec::new();
        let mut newest: Option<SystemTime> = None;

        for entry in read {
            let entry = match entry {
                Ok(entry) => entry,
                Err(err) => {
                    self.warn(dir, &err);
                    continue;
                }
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            // file_type() and metadata() on a DirEntry do not follow symlinks,
            // so a symlink to a directory is treated as a file here and is
            // never entered or offered.
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if is_dir {
                subdirs.push((name, entry.path()));
            } else {
                if let Ok(modified) = entry.metadata().and_then(|m| m.modified()) {
                    newest = newest.max(Some(modified));
                }
                file_names.push(name);
            }
        }

        let mut found: Vec<(PathBuf, String, String)> = Vec::new();
        for (name, path) in subdirs {
            if VCS_DIRS.contains(&name.as_str()) {
                continue;
            }
            if let Some(rule) = self.rules.match_dir(&name, &file_names, &path) {
                found.push((path, name, rule.name.clone()));
                continue;
            }
            if NEVER_DESCEND.contains(&name.as_str()) {
                continue;
            }
            if name.starts_with('.') && !self.opts.hidden {
                continue;
            }
            if self.opts.exclude.iter().any(|excluded| excluded == &path) {
                continue;
            }
            newest = newest.max(self.walk(&path));
        }

        // Pushed after the loop so that `newest` already includes every
        // subdirectory of this project.
        for (path, dir_name, rule) in found {
            self.out.artifacts.push(Artifact {
                path,
                dir_name,
                rule,
                project: dir.to_path_buf(),
                last_modified: newest,
                size_bytes: 0,
            });
        }
        newest
    }

    fn warn(&mut self, path: &Path, err: &std::io::Error) {
        self.out.warnings.push(ScanWarning {
            path: path.to_path_buf(),
            message: err.to_string(),
        });
    }
}

pub fn discover(
    roots: &[PathBuf],
    rules: &RuleSet,
    opts: &ScanOptions,
) -> std::io::Result<Discovery> {
    let mut canonical: Vec<PathBuf> = Vec::new();
    for root in roots {
        let path = fs::canonicalize(root)?;
        if !path.is_dir() {
            return Err(std::io::Error::other(format!(
                "{} is not a directory",
                root.display()
            )));
        }
        canonical.push(path);
    }
    // After sorting, a parent comes before its children, so a root that lies
    // inside an already kept root is dropped.
    canonical.sort();
    let mut kept: Vec<PathBuf> = Vec::new();
    for root in canonical {
        if !kept.iter().any(|k| root.starts_with(k)) {
            kept.push(root);
        }
    }

    let mut walker = Walker { rules, opts, out: Discovery::default() };
    for root in &kept {
        walker.walk(root);
    }
    Ok(walker.out)
}
```

In the real module, add
`use crate::model::{Artifact, ScanWarning};` and
`use crate::rules::{RuleSet, VCS_DIRS};`, return
`Result<Discovery, ScanError>` (step 7), keep the original `root` in the
error for the message, and store `kept` in `Discovery.roots`.

`Option<SystemTime>` orders `None` below every `Some`, which is why
`newest.max(..)` works without special cases.

### B.3 Discovery tests

```rust
use std::time::Duration;

fn rule(name: &str, dirs: &[&str], markers: &[&str], inner: &[&str]) -> Rule {
    let v = |x: &[&str]| x.iter().map(|s| s.to_string()).collect();
    Rule { name: name.into(), dirs: v(dirs), markers: v(markers), inner_markers: v(inner) }
}

fn rules() -> RuleSet {
    RuleSet::new(vec![
        rule("rust", &["target"], &["Cargo.toml"], &[]),
        rule("node", &["node_modules"], &["package.json"], &[]),
        rule("python-venv", &[".venv", "venv"], &[], &["pyvenv.cfg"]),
        rule("dotnet", &["bin", "obj"], &["*.csproj"], &[]),
    ])
    .unwrap()
}

/// Creates the file (and its parents) and sets its modification time to
/// `age_days` ago.
fn touch(path: &Path, age_days: u64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"x").unwrap();
    let time = SystemTime::now() - Duration::from_secs(age_days * 86_400);
    fs::File::options().write(true).open(path).unwrap().set_modified(time).unwrap();
}

/// Artifact paths relative to the root, sorted.
fn names(found: &Discovery, root: &Path) -> Vec<String> {
    let root = fs::canonicalize(root).unwrap();
    let mut names: Vec<String> = found
        .artifacts
        .iter()
        .map(|a| a.path.strip_prefix(&root).unwrap().display().to_string())
        .collect();
    names.sort();
    names
}

#[test]
fn finds_marked_dirs_only() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    touch(&r.join("a/Cargo.toml"), 0);
    touch(&r.join("a/target/debug/x"), 0);
    touch(&r.join("nomarker/target/x"), 0);
    touch(&r.join("web/package.json"), 0);
    touch(&r.join("web/node_modules/m/package.json"), 0);
    touch(&r.join("web/node_modules/m/node_modules/n/index.js"), 0);
    touch(&r.join("py/.venv/pyvenv.cfg"), 0);
    touch(&r.join("cs/app.csproj"), 0);
    touch(&r.join("cs/bin/x.dll"), 0);
    touch(&r.join("cs/obj/x.o"), 0);
    touch(&r.join(".hidden/p/Cargo.toml"), 0);
    touch(&r.join(".hidden/p/target/x"), 0);
    // A global install tree: lib/node_modules has no package.json next to it,
    // and the packages inside it must not be offered.
    touch(&r.join("lib/node_modules/npm/package.json"), 0);
    touch(&r.join("lib/node_modules/npm/node_modules/x/i.js"), 0);

    let found = discover(&[r.to_path_buf()], &rules(), &ScanOptions::default()).unwrap();
    assert_eq!(
        names(&found, r),
        ["a/target", "cs/bin", "cs/obj", "py/.venv", "web/node_modules"]
    );

    let opts = ScanOptions { hidden: true, ..Default::default() };
    let found = discover(&[r.to_path_buf()], &rules(), &opts).unwrap();
    assert!(names(&found, r).contains(&".hidden/p/target".to_string()));
}

#[test]
fn last_modified_ignores_artifacts_and_vcs() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    touch(&r.join("p/Cargo.toml"), 400);
    touch(&r.join("p/src/deep/main.rs"), 100);
    touch(&r.join("p/target/fresh.o"), 0);
    touch(&r.join("p/.git/index"), 0);

    let found = discover(&[r.to_path_buf()], &rules(), &ScanOptions::default()).unwrap();
    assert_eq!(found.artifacts.len(), 1);
    let modified = found.artifacts[0].last_modified.unwrap();
    let days = SystemTime::now().duration_since(modified).unwrap().as_secs() / 86_400;
    assert!((99..=101).contains(&days), "days = {days}");
}

#[test]
fn overlapping_roots_and_symlinks() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    touch(&r.join("p/Cargo.toml"), 0);
    touch(&r.join("p/target/x"), 0);
    touch(&r.join("q/Cargo.toml"), 0);
    #[cfg(unix)]
    std::os::unix::fs::symlink(r.join("p/target"), r.join("q/target")).unwrap();

    let roots = [r.to_path_buf(), r.join("p")];
    let found = discover(&roots, &rules(), &ScanOptions::default()).unwrap();
    assert_eq!(names(&found, r), ["p/target"]);
}

#[test]
fn excluded_paths_are_not_entered() {
    let tmp = tempfile::tempdir().unwrap();
    let r = fs::canonicalize(tmp.path()).unwrap();
    touch(&r.join("skip/p/Cargo.toml"), 0);
    touch(&r.join("skip/p/target/x"), 0);

    let opts = ScanOptions { hidden: false, exclude: vec![r.join("skip")] };
    let found = discover(std::slice::from_ref(&r), &rules(), &opts).unwrap();
    assert!(found.artifacts.is_empty());
}
```

### B.4 Sizes (`measure.rs`)

```rust
/// Disk usage of `path` and everything below it. Symlinks are not followed.
/// Unreadable entries count as zero.
pub fn dir_size(path: &Path) -> u64 {
    let own = fs::symlink_metadata(path).map(|m| disk_usage(&m)).unwrap_or(0);
    own + children_size(path)
}

fn children_size(dir: &Path) -> u64 {
    let Ok(read) = fs::read_dir(dir) else { return 0 };
    let mut total = 0;
    for entry in read.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        total += disk_usage(&meta);
        if meta.is_dir() {
            total += children_size(&entry.path());
        }
    }
    total
}

#[cfg(unix)]
fn disk_usage(meta: &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.blocks() * 512
}

#[cfg(not(unix))]
fn disk_usage(meta: &fs::Metadata) -> u64 {
    meta.len()
}

#[test]
fn sizes() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    fs::create_dir_all(r.join("big")).unwrap();
    fs::write(r.join("big/f"), vec![7u8; 1 << 20]).unwrap();
    fs::create_dir_all(r.join("small")).unwrap();
    fs::write(r.join("small/f"), b"x").unwrap();
    assert!(dir_size(&r.join("big")) >= 1 << 20);
    assert!(dir_size(&r.join("big")) > dir_size(&r.join("small")));
    assert_eq!(dir_size(&r.join("missing")), 0);
}
```

Block counts depend on the filesystem, so tests compare sizes and never
assert an exact number.

### B.5 Git guard (`gitcheck.rs`)

```rust
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, PartialEq, Eq)]
pub enum GitStatus {
    NotARepo,
    Untracked,
    Tracked,
    GitMissing,
    Failed(String),
}

pub fn find_repo_root(project: &Path) -> Option<PathBuf> {
    project
        .ancestors()
        .find(|dir| dir.join(".git").symlink_metadata().is_ok())
        .map(Path::to_path_buf)
}

pub fn git_status(project: &Path, dir_name: &str) -> GitStatus {
    if find_repo_root(project).is_none() {
        return GitStatus::NotARepo;
    }
    let output = Command::new("git")
        // Without this, a directory name containing * ? or [ is a glob.
        .arg("--literal-pathspecs")
        .arg("-C")
        .arg(project)
        .args(["ls-files", "-z", "--"])
        .arg(dir_name)
        // Inherited values would point git at a different repository.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdin(Stdio::null())
        .output();
    match output {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => GitStatus::GitMissing,
        Err(err) => GitStatus::Failed(err.to_string()),
        Ok(out) if !out.status.success() => {
            GitStatus::Failed(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
        Ok(out) if out.stdout.is_empty() => GitStatus::Untracked,
        Ok(_) => GitStatus::Tracked,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git").arg("-C").arg(dir).args(args).status().unwrap().success();
        assert!(ok, "git {args:?} failed");
    }

    #[test]
    fn git_guard() {
        if Command::new("git").arg("--version").output().is_err() {
            eprintln!("git not installed; skipping");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let plain = tmp.path().join("plain");
        fs::create_dir_all(plain.join("target")).unwrap();
        assert_eq!(git_status(&plain, "target"), GitStatus::NotARepo);

        let repo = tmp.path().join("repo");
        fs::create_dir_all(repo.join("sub/pkg/dist")).unwrap();
        fs::create_dir_all(repo.join("sub/pkg/node_modules")).unwrap();
        fs::create_dir_all(repo.join("sub/pkg/di*t")).unwrap();
        fs::write(repo.join("sub/pkg/dist/app.js"), "x").unwrap();
        fs::write(repo.join("sub/pkg/node_modules/m.js"), "x").unwrap();
        git(&repo, &["init", "-q"]);
        git(&repo, &["add", "sub/pkg/dist/app.js"]);
        let pkg = repo.join("sub/pkg");
        assert_eq!(git_status(&pkg, "dist"), GitStatus::Tracked);
        assert_eq!(git_status(&pkg, "node_modules"), GitStatus::Untracked);
        // Not a glob: `di*t` must not match the tracked `dist`.
        assert_eq!(git_status(&pkg, "di*t"), GitStatus::Untracked);
        assert_eq!(find_repo_root(&pkg), Some(repo.clone()));

        // A broken repository makes git fail. That is reported, not treated
        // as "untracked".
        let broken = tmp.path().join("broken");
        fs::create_dir_all(broken.join("target")).unwrap();
        fs::write(broken.join(".git"), "gitdir: /nonexistent/place\n").unwrap();
        assert!(matches!(git_status(&broken, "target"), GitStatus::Failed(_)));
    }
}
```

`git add` needs no commit and no user identity, so the tests work on a
machine without git configuration.

## Appendix C. Built-in rules

In this order (the order decides which rule wins when a directory name
appears in more than one). 19 rules.

| # | Name | Directories | Markers next to the directory | Markers inside it |
|---|------|-------------|-------------------------------|-------------------|
| 1 | `rust` | `target` | `Cargo.toml` | |
| 2 | `maven` | `target` | `pom.xml` | |
| 3 | `sbt` | `target` | `build.sbt` | |
| 4 | `gradle` | `build`, `.gradle` | `build.gradle`, `build.gradle.kts`, `settings.gradle`, `settings.gradle.kts` | |
| 5 | `node` | `node_modules`, `.next`, `.nuxt`, `.svelte-kit`, `.turbo`, `.parcel-cache`, `.angular` | `package.json` | |
| 6 | `python-venv` | `.venv`, `venv` | | `pyvenv.cfg` |
| 7 | `python-cache` | `.pytest_cache`, `.mypy_cache`, `.ruff_cache`, `.tox`, `.nox` | `pyproject.toml`, `setup.py`, `setup.cfg`, `requirements.txt`, `tox.ini`, `noxfile.py` | `CACHEDIR.TAG` |
| 8 | `go` | `vendor` | `go.mod` | |
| 9 | `php-composer` | `vendor` | `composer.json` | |
| 10 | `zig` | `.zig-cache`, `zig-cache`, `zig-out` | `build.zig` | |
| 11 | `cmake` | `build`, `cmake-build-debug`, `cmake-build-release`, `cmake-build-relwithdebinfo`, `cmake-build-minsizerel` | | `CMakeCache.txt` |
| 12 | `dotnet` | `bin`, `obj` | `*.csproj`, `*.fsproj`, `*.vbproj` | |
| 13 | `swift` | `.build` | `Package.swift` | |
| 14 | `elixir` | `_build`, `deps` | `mix.exs` | |
| 15 | `haskell` | `dist-newstyle`, `.stack-work` | `*.cabal`, `cabal.project`, `stack.yaml`, `package.yaml` | |
| 16 | `terraform` | `.terraform` | `*.tf` | |
| 17 | `dart` | `.dart_tool`, `build` | `pubspec.yaml` | |
| 18 | `ocaml-dune` | `_build` | `dune-project` | |
| 19 | `direnv` | `.direnv` | `.envrc` | |

## Appendix D. Other reference code

### D.1 Changelog (`crates/hx/src/meta/changelog.rs`)

```rust
pub const CHANGELOG: &str = include_str!("../../../../CHANGELOG.md");

/// Returns the section of `changelog` whose `## [name]` heading matches
/// `name` (ASCII case-insensitive), heading line included, trailing
/// whitespace removed. A section ends before the next `## ` heading.
pub fn section<'a>(changelog: &'a str, name: &str) -> Option<&'a str> {
    let mut start: Option<usize> = None;
    let mut offset = 0;
    for line in changelog.split_inclusive('\n') {
        if line.starts_with("## ") {
            if let Some(start) = start {
                return Some(changelog[start..offset].trim_end());
            }
            if heading_name(line).is_some_and(|h| h.eq_ignore_ascii_case(name)) {
                start = Some(offset);
            }
        }
        offset += line.len();
    }
    start.map(|start| changelog[start..].trim_end())
}

fn heading_name(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("## [")?;
    let end = rest.find(']')?;
    Some(&rest[..end])
}

/// The entry for the running version, or the unreleased notes when this
/// build predates the first release.
pub fn current<'a>(changelog: &'a str, version: &str) -> Option<&'a str> {
    section(changelog, version).or_else(|| section(changelog, "Unreleased"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "# Changelog\n\nIntro.\n\n## [Unreleased]\n\n### Added\n\n- next thing\n\n## [0.2.0] - 2027-01-01\n\n### Added\n\n- two\n\n## [0.1.0] - 2026-12-01\n\n### Added\n\n- one\n";

    #[test]
    fn sections() {
        assert_eq!(section(LOG, "0.2.0"), Some("## [0.2.0] - 2027-01-01\n\n### Added\n\n- two"));
        assert_eq!(section(LOG, "0.1.0"), Some("## [0.1.0] - 2026-12-01\n\n### Added\n\n- one"));
        assert_eq!(section(LOG, "unreleased"), Some("## [Unreleased]\n\n### Added\n\n- next thing"));
        assert_eq!(section(LOG, "9.9.9"), None);
        assert_eq!(section(LOG, "0.1"), None);
        assert_eq!(current(LOG, "0.0.0"), section(LOG, "Unreleased"));
        assert_eq!(current(LOG, "0.1.0"), section(LOG, "0.1.0"));
        assert_eq!(section("## [1.0.0]", "1.0.0"), Some("## [1.0.0]"));
        assert_eq!(section("", "1.0.0"), None);
    }
}
```

The `include_str!` path is relative to the source file's directory:
`crates/hx/src/meta/` up four levels is the workspace root.

### D.2 Config loading (`crates/hx-core/src/config.rs`)

```rust
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

use serde::de::DeserializeOwned;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read config file {}: {source}", path.display())]
    Read { path: PathBuf, source: io::Error },
    #[error("invalid config file {}:\n{message}", path.display())]
    Parse { path: PathBuf, message: String },
}

/// The default config location: `$XDG_CONFIG_HOME/hx/config.toml` when that
/// variable holds an absolute path, else `$HOME/.config/hx/config.toml`.
pub fn default_path(xdg_config_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    let base = match xdg_config_home.map(Path::new) {
        Some(xdg) if xdg.is_absolute() => xdg.to_path_buf(),
        _ => {
            let home = home.filter(|h| !h.is_empty())?;
            Path::new(home).join(".config")
        }
    };
    Some(base.join("hx").join("config.toml"))
}

/// Loads the config. An explicitly named file must exist; a missing default
/// file yields `T::default()`.
pub fn load<T: DeserializeOwned + Default>(explicit: Option<&Path>) -> Result<T, ConfigError> {
    let (path, required) = match explicit {
        Some(path) => (path.to_path_buf(), true),
        None => {
            let xdg = env::var_os("XDG_CONFIG_HOME");
            let home = env::var_os("HOME");
            match default_path(xdg.as_deref(), home.as_deref()) {
                Some(path) => (path, false),
                None => return Ok(T::default()),
            }
        }
    };
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if !required && err.kind() == io::ErrorKind::NotFound => {
            return Ok(T::default());
        }
        Err(source) => return Err(ConfigError::Read { path, source }),
    };
    toml::from_str(&text).map_err(|err| ConfigError::Parse { path, message: err.to_string() })
}
```

An empty path is not absolute, so an empty `XDG_CONFIG_HOME` falls through to
`$HOME/.config` without a separate check. Verified: the five `default_path`
cases of step 5, loading a valid file, the error for a missing named file,
and the error for an unknown key.

### D.3 Prompts (`crates/hx/src/commands/clean/prompt.rs`)

The `inquire` calls below were verified in a pseudo-terminal: every entry
starts ticked, Space unticks, Enter returns the remaining indices, Esc gives
`OperationCanceled`, Ctrl-C gives `OperationInterrupted`, and the prompt is
drawn on stderr. `inquire` returns an error when stdin is not a terminal,
which is why the mode check of 4.2 happens first.

```rust
use std::io::{self, BufRead, Write};

use hx_clean::Artifact;
use hx_core::human::format_size;

use super::render::plural;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllChoice {
    Yes,
    Edit,
    No,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Picked {
    Indices(Vec<usize>),
    Cancelled,
    Interrupted,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Selection {
    /// Indices into the artifact list, ascending.
    Delete(Vec<usize>),
    Cancelled,
    Interrupted,
}

pub trait Prompter {
    fn confirm_all(&mut self, count: usize, bytes: u64) -> anyhow::Result<AllChoice>;
    fn pick(&mut self, rows: &[String]) -> anyhow::Result<Picked>;
    fn confirm_selected(&mut self, count: usize, bytes: u64) -> anyhow::Result<bool>;
}

pub fn parse_all_choice(line: &str) -> AllChoice {
    match line.trim().to_ascii_lowercase().as_str() {
        "y" | "yes" => AllChoice::Yes,
        "e" | "edit" => AllChoice::Edit,
        _ => AllChoice::No,
    }
}

pub fn parse_yes(line: &str) -> bool {
    matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

/// The flow of section 4.5. `rows[i]` is the table row of `artifacts[i]`.
pub fn select(
    prompter: &mut dyn Prompter,
    artifacts: &[Artifact],
    rows: &[String],
) -> anyhow::Result<Selection> {
    let total: u64 = artifacts.iter().map(|a| a.size_bytes).sum();
    match prompter.confirm_all(artifacts.len(), total)? {
        AllChoice::Yes => return Ok(Selection::Delete((0..artifacts.len()).collect())),
        AllChoice::No => return Ok(Selection::Cancelled),
        AllChoice::Edit => {}
    }
    let mut indices = match prompter.pick(rows)? {
        Picked::Indices(indices) => indices,
        Picked::Cancelled => return Ok(Selection::Cancelled),
        Picked::Interrupted => return Ok(Selection::Interrupted),
    };
    if indices.is_empty() {
        return Ok(Selection::Cancelled);
    }
    indices.sort_unstable();
    let bytes: u64 = indices.iter().map(|&i| artifacts[i].size_bytes).sum();
    if prompter.confirm_selected(indices.len(), bytes)? {
        Ok(Selection::Delete(indices))
    } else {
        Ok(Selection::Cancelled)
    }
}

pub struct TerminalPrompter;

impl TerminalPrompter {
    fn ask(question: &str) -> io::Result<String> {
        let mut err = io::stderr().lock();
        write!(err, "{question}")?;
        err.flush()?;
        let mut line = String::new();
        io::stdin().lock().read_line(&mut line)?;
        Ok(line)
    }
}

impl Prompter for TerminalPrompter {
    fn confirm_all(&mut self, count: usize, bytes: u64) -> anyhow::Result<AllChoice> {
        let question = format!(
            "Delete all {} ({})? [y]es / [e]dit selection / [N]o: ",
            plural(count, "directory", "directories"),
            format_size(bytes),
        );
        Ok(parse_all_choice(&Self::ask(&question)?))
    }

    fn pick(&mut self, rows: &[String]) -> anyhow::Result<Picked> {
        let picked = inquire::MultiSelect::new("Select directories to delete", rows.to_vec())
            .with_all_selected_by_default()
            .with_page_size(15)
            .raw_prompt();
        match picked {
            Ok(items) => Ok(Picked::Indices(items.into_iter().map(|item| item.index).collect())),
            Err(inquire::InquireError::OperationCanceled) => Ok(Picked::Cancelled),
            Err(inquire::InquireError::OperationInterrupted) => Ok(Picked::Interrupted),
            Err(err) => Err(err.into()),
        }
    }

    fn confirm_selected(&mut self, count: usize, bytes: u64) -> anyhow::Result<bool> {
        let question = format!(
            "Delete {} ({})? [y/N]: ",
            plural(count, "directory", "directories"),
            format_size(bytes),
        );
        Ok(parse_yes(&Self::ask(&question)?))
    }
}
```

`plural(3, "directory", "directories")` returns `"3 directories"`, so the
first prompt reads `Delete all 3 directories (17.4 GiB)? …`.

## Appendix E. Agent reference text

### E.1 `crates/hx/agents-help/overview.md`

````markdown
# hx agent reference

hx (Hyper eXperience) automates routine developer-environment tasks. This is
the machine-oriented reference; `hx --help` is the version for people.

## Conventions

- hx asks questions only when stdin, stdout and stderr are all terminals.
  Otherwise a command that would ask exits with code 2 and changes nothing.
  Pass the flag that answers the question (`--yes`) or avoids it
  (`--dry-run`).
- Results go to stdout. Prompts, progress, notes and warnings go to stderr.
- With `--json`, a command prints exactly one JSON object on stdout.
- Destructive commands accept `--dry-run`. Run that first, read the result,
  then run the same command with `--yes`.

## Exit codes

| Code | Meaning |
|------|---------|
| 0 | Success. Includes "nothing to do", a dry run, and a prompt answered "no". |
| 1 | Runtime failure: I/O error, invalid config file, or an operation failed. |
| 2 | Invalid invocation: unknown flag, bad value, or a missing `--yes`/`--dry-run` outside a terminal. |
| 130 | Interrupted with Ctrl-C. |

## Global flags

| Flag | Effect |
|------|--------|
| `--help`, `-h` | Help for people. Also `hx <command> --help`. |
| `--agents-help` | This reference. `hx <command> --agents-help` prints only that command's section. |
| `--version`, `-V` | Prints `hx <version>`. |
| `--changelog` | Changelog entry for the running version, as Markdown. |
| `--full-changelog` | The complete changelog, as Markdown. |
| `--config <FILE>` | Config file to use; also read from `HX_CONFIG`. Default: `$XDG_CONFIG_HOME/hx/config.toml`, else `~/.config/hx/config.toml`. A missing default file is fine; a missing named file is an error. |

## Commands

| Command | Purpose |
|---------|---------|
| `hx clean` | Find and delete regenerable build and dependency directories. |
````

### E.2 `crates/hx/agents-help/clean.md`

`````markdown
## hx clean

Finds directories that tools can regenerate (`target`, `node_modules`,
`.venv` and similar) under the given paths, reports each one's size and how
long ago its project was last modified, and deletes the confirmed ones.
Deletion is permanent; there is no trash and no undo.

### Synopsis

```
hx clean [PATH]... [--older-than <AGE>] [--hidden] [--dry-run | --yes] [--json]
```

### Arguments and flags

| Flag | Effect |
|------|--------|
| `PATH...` | Directories to scan recursively. Default: the current directory. |
| `--older-than <AGE>` | Keep only projects last modified at least AGE ago. AGE is a whole number and a unit: `d` days, `w` weeks, `m` months (30 days), `y` years (365 days). Examples: `30d`, `8w`, `6m`, `1y`. Note that `m` is months, not minutes. |
| `--dry-run`, `-n` | List what would be deleted. Deletes nothing. |
| `--yes`, `-y` | Delete everything listed, without asking. Cannot be combined with `--dry-run`. |
| `--json` | Print one JSON report on stdout instead of the table. Requires `--dry-run` or `--yes`. |
| `--hidden` | Also search inside hidden directories. Off by default so tool-managed trees such as `~/.cache` or `~/.nvm` are left alone. |

Outside a terminal, one of `--dry-run` or `--yes` is required. Without it the
command exits with code 2 and deletes nothing.

### Workflow for agents

1. List: `hx clean <PATH> --dry-run --json`
2. Read `artifacts` in the report. Narrow the listing with `PATH` and
   `--older-than` until it contains only what should be deleted. There is no
   flag for choosing single directories; to target one project, pass that
   project's directory as `PATH`.
3. Delete: run the same command with `--yes` in place of `--dry-run`.

Do not run `hx clean --yes` on a path the user did not ask you to clean.

### What is listed

A directory is listed only when all of these hold:

1. Its name belongs to a rule and one of the rule's marker files exists,
   next to the directory (`target` needs `Cargo.toml` beside it) or inside it
   (`.venv` needs `.venv/pyvenv.cfg`).
2. Git tracks no file inside it. Directories with tracked files are reported
   as skipped and never deleted.
3. It is a real directory, not a symlink, and is not inside a hidden
   directory (unless `--hidden`), a version-control directory, an installed
   package tree (`node_modules`, `site-packages`), or another listed
   directory.

Built-in rules:

| Rule | Directories | Marker |
|------|-------------|--------|
| `rust` | `target` | `Cargo.toml` beside |
| `maven` | `target` | `pom.xml` beside |
| `sbt` | `target` | `build.sbt` beside |
| `gradle` | `build`, `.gradle` | `build.gradle(.kts)` or `settings.gradle(.kts)` beside |
| `node` | `node_modules`, `.next`, `.nuxt`, `.svelte-kit`, `.turbo`, `.parcel-cache`, `.angular` | `package.json` beside |
| `python-venv` | `.venv`, `venv` | `pyvenv.cfg` inside |
| `python-cache` | `.pytest_cache`, `.mypy_cache`, `.ruff_cache`, `.tox`, `.nox` | a Python project file beside, or `CACHEDIR.TAG` inside |
| `go` | `vendor` | `go.mod` beside |
| `php-composer` | `vendor` | `composer.json` beside |
| `zig` | `.zig-cache`, `zig-cache`, `zig-out` | `build.zig` beside |
| `cmake` | `build`, `cmake-build-*` | `CMakeCache.txt` inside |
| `dotnet` | `bin`, `obj` | `*.csproj`, `*.fsproj` or `*.vbproj` beside |
| `swift` | `.build` | `Package.swift` beside |
| `elixir` | `_build`, `deps` | `mix.exs` beside |
| `haskell` | `dist-newstyle`, `.stack-work` | `*.cabal`, `cabal.project`, `stack.yaml` or `package.yaml` beside |
| `terraform` | `.terraform` | `*.tf` beside |
| `dart` | `.dart_tool`, `build` | `pubspec.yaml` beside |
| `ocaml-dune` | `_build` | `dune-project` beside |
| `direnv` | `.direnv` | `.envrc` beside |

The project of a listed directory is its parent directory. A project's last
modification is the newest modification time among the files in its tree,
not counting listed directories, version-control directories, installed
package trees, or hidden directories. When there is no such file the age is
unknown, and the project never passes `--older-than`.

Sizes are disk usage, not apparent file size. Files hard-linked from
elsewhere (pnpm, uv) are counted in full, so the space actually freed can be
smaller than reported.

### JSON report

```json
{
  "schema_version": 1,
  "dry_run": true,
  "roots": ["/home/u/sources"],
  "git_available": true,
  "artifacts": [
    {
      "path": "/home/u/sources/foo/target",
      "project": "/home/u/sources/foo",
      "dir": "target",
      "rule": "rust",
      "size_bytes": 13314398618,
      "last_modified_unix": 1764000000,
      "age_days": 371,
      "status": "would_delete",
      "error": null
    }
  ],
  "skipped": [
    { "path": "/home/u/sources/legacy/build", "reason": "git_tracked", "detail": null }
  ],
  "warnings": [
    { "path": "/home/u/sources/locked", "message": "Permission denied (os error 13)" }
  ],
  "summary": { "found": 1, "found_bytes": 13314398618, "deleted": 0, "deleted_bytes": 0, "failed": 0 }
}
```

- `artifacts` is sorted by `size_bytes`, largest first.
- `status` is `would_delete` in a dry run, otherwise `deleted` or `failed`;
  `error` holds the reason for `failed`.
- `last_modified_unix` and `age_days` are `null` when the age is unknown.
- `skipped[].reason` is `git_tracked` or `git_check_failed`.
- `warnings` lists directories that could not be read during the scan.
- `git_available` is `false` when git could not be started; the tracked-file
  check was then not applied.
- The exit code is 1 when `summary.failed` is greater than 0.

### Configuration

In the hx config file:

```toml
[clean]
disable = ["dotnet"]            # built-in rule names to turn off

[[clean.rules]]                 # extra rules, checked before the built-in ones
name = "my-cache"
dirs = [".my-cache"]            # directory names to match
markers = ["my-tool.toml"]      # any of these beside the directory; exact name or *suffix
inner_markers = []              # or any of these inside it; exact name
```

Every rule needs at least one marker. Unknown keys and unknown names in
`disable` are errors.
`````
