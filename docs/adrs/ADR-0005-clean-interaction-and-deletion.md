# ADR-0005: `hx clean` scope, staleness, confirmation and deletion

- Status: Accepted
- Date: 2026-11-30

## Context

PLAN-0001 asks that `hx clean` find regenerable directories, show their sizes and
when the project was last modified, ask before removing them, and support
cleaning only stale projects. Several behaviours had more than one reasonable
answer; this ADR records the ones chosen.

## Decision

### Scope

`hx clean` scans the current directory. `hx clean PATH...` scans the given
directories instead. There are no configured default roots and hx never scans
the home directory on its own.

### Project and last-modified time

The project of an artifact directory is its parent directory. The project's
last-modified time is the newest modification time of the files in the
project's tree, not counting anything inside artifact directories, VCS
directories, unmatched `node_modules`/`site-packages`, and (unless `--hidden`)
hidden directories. Directory timestamps are ignored, because creating or
deleting an artifact directory changes its parent's timestamp.

This works without git and counts uncommitted work. `--older-than <AGE>` keeps
only projects whose last modification is at least AGE ago; AGE is an integer
and a unit, `d`, `w`, `m` (30 days) or `y` (365 days). A project with no files
to date has an unknown age and never passes the filter.

### Size

Sizes are disk usage (allocated blocks), summed over everything in the
directory without following symlinks. Hard links are not deduplicated, so for
pnpm- or uv-style directories the space actually freed can be smaller than
shown. Output says "Deleted N directories (X)", not "freed X".

### Confirmation

After the table, everything listed is selected. The prompt offers three
answers: delete all, edit the selection, or cancel (the default). Editing
opens a checklist with every row ticked, where rows can be unticked; a final
yes/no then confirms the reduced set.

### Non-interactive use

- `--dry-run` lists and deletes nothing.
- `--yes` deletes everything listed without asking.
- Without either, hx prompts only if stdin, stdout and stderr are all
  terminals; otherwise it exits with code 2 and deletes nothing.
- `--json` replaces the table with one JSON report and requires `--dry-run`
  or `--yes`.

### Deletion

Deletion is permanent. There is no trash option: the directories are
regenerable by definition, and moving them to a trash would not free space.
A failed deletion is reported, the remaining ones still run, and the exit
code is 1.

## Consequences

- The default run is safe to try: nothing is deleted without an explicit
  answer, and Enter means "no".
- Scripts and agents have a two-step protocol: `--dry-run --json`, then
  `--yes`.
- A project touched only inside a hidden directory (for example `.github/`)
  looks older than it is. Accepted for the simpler and faster walk.
- There is no undo. The git guard and marker rules of ADR-0004 carry the
  safety burden.

## Alternatives considered

- Last git commit as the staleness signal: ignores uncommitted work and
  needs a fallback for projects without git.
- Per-project yes/no prompts: tedious once a scan finds dozens of directories.
- Trash by default: reports freed space that is not free, and adds a
  platform-specific dependency.
