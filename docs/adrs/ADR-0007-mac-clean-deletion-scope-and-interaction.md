# ADR-0007: `hx mac-clean` deletes permanently; scope, platform and interaction

- Status: Accepted
- Date: 2026-11-30

## Context

PLAN-0002 asks that `hx mac-clean` scan macOS for typical leftovers and stale
files and folders, show them, and ask before removing them. ADR-0006 records
how items are found. This ADR records what happens to them, where the command
looks, how it behaves off macOS, and how it talks to the user.

The main question was whether to delete or to move to the Trash. `hx clean`
deletes permanently (ADR-0005) because what it deletes can be regenerated.
Here that is true for caches, logs and Xcode files, but not for leftovers:
they are found by a heuristic and can be the only copy of someone's data.

## Decision

### Removal is permanent

Confirmed items are deleted at once: a file is unlinked, a directory is
removed with everything in it. There is no trash and no undo. The owner
decided this on 2026-11-30, against a first design that moved items to the
Trash. It frees space at once and matches `hx clean`.

- Symlinks inside a deleted directory are removed, never followed.
- Immediately before deleting, the path is checked again, independently of
  the scan: it must be an entry directly inside one of the locations of
  ADR-0006 below the home directory, its name must be neither protected nor
  hidden, and it must not be a symlink. A path that fails is not deleted and
  counts as a failure.
- A failed deletion is reported, the remaining ones still run, and the exit
  code is 1. A directory whose deletion failed can be partly gone.
- Output says "Deleted N items (X)", not "freed X".

Because nothing can be put back, the rules of ADR-0006 and the confirmation
below are the whole protection against a wrong guess.

### Scope

The command works on one home directory: the locations of ADR-0006 under it.
It does not touch `/Library`, `/private/var`, other users, the Trash, or
anything that needs root.

### Platform, `--home` and `--apps`

- On macOS the home directory is `$HOME` and the app directories are
  `/Applications`, `~/Applications` and the config's `app_dirs`.
- `--home <DIR>` names another home directory. It requires `--apps <DIR>`
  (repeatable), which then lists every app directory: with a foreign home
  directory the local `/Applications` says nothing about what is installed.
  Directories given with `--apps` must exist.
- On any other system `--home` and `--apps` are required; without them the
  command exits 2. This makes a mounted macOS home directory cleanable from
  Linux, and lets every test run on Linux against a directory tree it built.
- A home directory without a `Library` directory is refused (exit 1).

### What is listed by default

`--older-than` defaults to `30d` and applies to every kind. `--min-size`
defaults to `1M` and applies to the stale kinds. `--kind` limits the search
to some kinds; the config's `disable` turns kinds off, and a kind named with
`--kind` is searched regardless.

### Interaction

The same contract as `hx clean` (ADR-0003, ADR-0005), word for word where
possible:

- after the table, everything listed is selected; the prompt offers delete
  all, edit the selection in a checklist, or cancel (the default);
- `--dry-run` lists and deletes nothing; `--yes` deletes everything listed;
- without either, hx prompts only when stdin, stdout and stderr are all
  terminals, and otherwise exits 2;
- `--json` replaces the table with one JSON report and requires `--dry-run`
  or `--yes`.

The mode table, the prompt flow, the spinner and the small text helpers move
from `commands/clean` to a shared `ui` module in the `hx` binary, so both
commands use one implementation. Only the nouns of the questions
("directories", "items") and the title of the checklist are parameters.

## Consequences

- Space is freed at once and the command has one behaviour, the same as
  `hx clean`.
- A false positive among the leftovers is lost data. What stands between the
  heuristic and that loss: the conservative rules of ADR-0006 (whole vendors,
  proof of an app, a quiet period), the listing with the kind of every row, a
  prompt whose default is "no", `--dry-run`, and the config's `ignore` and
  `app_dirs`. Documentation says plainly that leftovers are a rule of thumb
  and that `--kind cache,log,xcode,installer` leaves them out.
- `--yes` deletes leftovers without a question. Agents are told to show the
  listing to the user first when it contains leftovers.
- No platform-specific code and no new dependency for removal: the command
  compiles and passes its tests on Linux.
- macOS denies terminals without Full Disk Access parts of `~/Library`. Items
  that cannot be read are left out with a warning; items that cannot be
  deleted are reported as failures.
- There is no way to choose single items from the command line. Agents narrow
  the listing with `--kind`, `--older-than` and `--min-size`, and exclude
  names with the config's `ignore`.

## Alternatives considered

- Moving to the Trash, one folder per run with each item under its old path.
  This was the first design, and the owner rejected it. Every wrong guess
  could be put back; against that, it frees no space until the Trash is
  emptied, behaves differently from `hx clean`, gives no Finder "Put Back",
  and depends on what macOS lets a terminal do in `~/.Trash`.
- The Trash for leftovers and deletion for the stale kinds: two mechanisms,
  two sets of words in every prompt and report.
- A `--trash` flag next to permanent deletion: more surface for a path few
  would choose; it can be added later without changing the default.
- Refusing to run off macOS: simpler to explain, and leaves the command with
  no end-to-end tests where it is developed.
- Scanning system-wide locations with `sudo`: larger gains, larger damage
  when wrong, and nothing there belongs to the user alone.
