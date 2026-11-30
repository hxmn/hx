# hx

hx (Hyper eXperience) is a command-line tool that automates routine
developer-environment tasks.

## `hx clean`

`hx clean` finds directories that tools can regenerate (`target`,
`node_modules`, `.venv`, `build` and similar), shows each one's size and how
long ago its project was last modified, and deletes the ones you confirm.

```console
$ hx clean ~/sources
      SIZE  ARTIFACT      MODIFIED      PROJECT
  12.4 GiB  target        8 months ago  ~/sources/foo
   3.1 GiB  node_modules  1 year ago    ~/sources/web-app
   1.9 GiB  .venv         2 days ago    ~/sources/ml-exp

Found 3 directories in 3 projects (17.4 GiB).
Delete all 3 directories (17.4 GiB)? [y]es / [e]dit selection / [N]o:
```

Answer `y` to delete everything listed, `e` to untick some rows in a
checklist first, or press Enter to cancel.

Common invocations:

```bash
hx clean                             # scan the current directory, then ask
hx clean ~/sources --older-than 90d  # only projects untouched for 90 days
hx clean ~/sources --dry-run         # list only, delete nothing
```

Ages take a whole number and a unit: `d` days, `w` weeks, `m` months
(30 days) or `y` years. `--yes` deletes without asking and `--json` prints a
machine-readable report; see `hx clean --help`.

### Safety

A directory is offered only when a marker file confirms what it is (for
example `Cargo.toml` next to `target`, or `pyvenv.cfg` inside `.venv`) and
git tracks no file inside it. Symlinks are never followed, and hidden
directories are not searched unless you pass `--hidden`. Deletion is
permanent: there is no trash and no undo.

### Configuration

hx reads `$XDG_CONFIG_HOME/hx/config.toml`, else `~/.config/hx/config.toml`,
or the file given with `--config` or `HX_CONFIG`.

```toml
[clean]
disable = ["dotnet", "go"]      # built-in rule names to turn off

[[clean.rules]]                 # extra rules, checked before the built-in ones
name = "my-cache"
dirs = [".my-cache"]
markers = ["my-tool.toml"]      # next to the directory; exact name or *suffix
inner_markers = []              # directly inside the directory; exact name
```

`hx --agents-help` lists the built-in rules.

## Other flags

| Flag | Prints |
|------|--------|
| `hx --help` | Help for people. |
| `hx --agents-help` | The reference for AI agents, as Markdown. |
| `hx --version` | The version. |
| `hx --changelog` | What changed in this version. |
| `hx --full-changelog` | The whole changelog. |

## Build and test

```bash
make build      # debug build
make check      # format check, clippy and tests: run before every commit
make install    # install hx with cargo
```

`make` alone lists every target.

Design decisions are recorded in [`docs/adrs/`](docs/adrs/), and plans in
[`docs/plans/`](docs/plans/).
