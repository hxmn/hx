# PLAN-0002 `hx mac-clean`: implementation plan and handoff

| | |
|---|---|
| Status | Ready for implementation |
| Date | 2026-11-30 |
| Delivers | hx 0.2.0: `hx mac-clean` |
| Builds on | hx 0.1.0 at commit `ec75aba` (`docs: add AGENTS.md for coding agents`) |
| Decisions | [ADR-0006](../../adrs/ADR-0006-mac-clean-detection-and-safety.md), [ADR-0007](../../adrs/ADR-0007-mac-clean-deletion-scope-and-interaction.md); conventions of [ADR-0001](../../adrs/ADR-0001-workspace-and-crate-boundaries.md), [ADR-0002](../../adrs/ADR-0002-embedded-changelog-and-versioning.md), [ADR-0003](../../adrs/ADR-0003-agent-help.md) |
| Toolchain | Rust 1.100 stable, edition 2024 |

## 1. Goal

**PLAN-0002.** When I run `hx mac-clean`, it scans macOS for typical leftovers and
stale files and folders, shows them, and asks me before removing them.

"Leftovers" are what uninstalled apps leave in `~/Library`. "Stale" means
caches, logs, Xcode build output and installer files that nothing has touched
for a month. "Removing" means deleting, at once and for good, exactly as
`hx clean` does. The owner decided that on 2026-11-30; a first draft of this
plan moved items to the Trash instead, and nothing of that remains.

What the finished command looks like:

```
$ hx mac-clean
      SIZE  KIND       MODIFIED      PATH
   8.2 GiB  xcode      5 months ago  ~/Library/Developer/Xcode/DerivedData/Shop-bxkqzt
   1.3 GiB  leftover   1 year ago    ~/Library/Application Support/com.example.Editor
 612.0 MiB  cache      3 months ago  ~/Library/Caches/Homebrew
 148.3 MiB  installer  8 months ago  ~/Downloads/Editor-2.1.dmg
   4.0 KiB  leftover   1 year ago    ~/Library/Preferences/com.example.Editor.plist

Found 5 items (10.2 GiB).
Delete all 5 items (10.2 GiB)? [y]es / [e]dit selection / [N]o: e
? Select items to delete
> [x]    8.2 GiB  xcode      5 months ago  ~/Library/Developer/Xcode/DerivedData/Shop-bxkqzt
  [x]    1.3 GiB  leftover   1 year ago    ~/Library/Application Support/com.example.Editor
  [ ]  612.0 MiB  cache      3 months ago  ~/Library/Caches/Homebrew
  [ ]  148.3 MiB  installer  8 months ago  ~/Downloads/Editor-2.1.dmg
  [x]    4.0 KiB  leftover   1 year ago    ~/Library/Preferences/com.example.Editor.plist
Delete 3 items (9.5 GiB)? [y/N]: y
Deleted 3 items (9.5 GiB).
```

What gets built:

- a new domain crate `hx-mac-clean` (locations, installed apps, scan,
  deletion, config section);
- a shared `ui` module in the `hx` binary, so that `hx clean` and
  `hx mac-clean` use one mode table, one prompt flow and one spinner;
- the command module, its agent reference, end-to-end tests, README section;
- release 0.2.0.

**You will most likely work on Linux. That is expected.** The command is for
macOS, but it never calls a macOS API: the home directory and the app
directories are parameters (`--home`, `--apps`), and every test builds a fake
macOS home directory in a temporary directory. You cannot test on a real Mac
and you are not asked to. Section 6.3 lists what the owner checks on one.

## 2. How to work from this document

Section 3 lists what is already decided. Section 4 is the behaviour contract.
Section 5 is the work, as an ordered list of steps; each step is one commit.
Section 6 is the acceptance run. The appendices hold the code and text of
every step.

**Read sections 1 to 7 completely before you start (about 1,000 lines). Do not
read the appendices up front.** Open the appendix of a step when you reach
that step.

Rules for the implementer:

1. **Do the steps in order, one commit per step,** using the commit message
   given. Each commit must pass the gate in section 5.0 on its own. Do not
   push, tag, or open a pull request.
2. **Decisions in section 3 are settled.** Do not reopen them or pick a
   different library. If something in this plan cannot work as written, make
   the smallest change that keeps the behaviour in section 4, and list it in
   your final report. If the change would alter what users see (flags, output
   text, exit codes) or what gets deleted, stop and ask instead.
3. **Build only what is specified.** No extra flags, config keys, kinds,
   locations, colours, dependencies or abstractions. Ideas go in your final
   report under "follow-ups". Section 7 lists things that were considered and
   left out.
4. **Never run `hx mac-clean` on a real home directory.** It deletes
   permanently. Always pass `--home` and `--apps` with directories you
   created under `mktemp -d` or `tempfile`. On Linux a run without them
   refuses to start. On a Mac it works on the owner's own `~/Library`: do
   not do that, not even with `--dry-run`. The old rule also still holds:
   never run a deleting `hx clean` outside a temporary directory.
5. **Take the code from the appendices as given, with the tool of section
   2.1.** Every listing was compiled, formatted and tested against the
   toolchain and crate versions named here, step by step, in the order of
   section 5. Do not retype listings, shorten them, or "improve" them. If the
   gate fails right after you applied a step, the cause is almost certainly
   the environment (another base commit, another toolchain, a step applied
   twice or out of order): find that cause; do not edit the listing to make
   an error go away.
6. **Do not change `hx clean`.** Step 2 moves some of its code into a shared
   module without changing what it does, or even its names. Do not edit
   `crates/hx/tests/clean.rs`,
   `crates/hx/tests/meta.rs`, or anything in `crates/hx-clean`. If one of
   those tests fails, your change is wrong, not the test.
7. **Keep the terminal out of the libraries.** `hx-core` and `hx-mac-clean`
   contain no `println!`, `eprintln!`, prompts or progress bars (ADR-0001).
   `hx-mac-clean` does not depend on `hx-core` or `hx-clean`.
8. **Tests must not change process environment variables** (`set_var` is
   `unsafe` in edition 2024 and the workspace forbids `unsafe`).
9. **Commit `Cargo.lock` together with the step that changes it.** Cargo
   updates it during the build. Steps 3, 4, 6, 7, 8, 9 and 12 change it.

When you finish, report: the list of commits, the output of the gate on the
last commit, the output of the acceptance script in section 6.1, any
deviation from this plan with the reason, and follow-up ideas.

### 2.1 The step tool

The appendices contain two kinds of blocks, each introduced by a marker line
that Markdown does not display:

- `<!-- hx:file step=N path=P -->` followed by a code block: the complete
  content of the file `P`. The file is new, or is replaced as a whole.
- `<!-- hx:patch step=N -->` followed by a `diff` block: a patch, in
  `git diff` format, to files that already exist.

The tool below writes every file and applies every patch of one step. It is
part of this plan, not of hx: keep it outside the repository and do not
commit it.

<!-- hx:tool -->
```python
#!/usr/bin/env python3
"""Writes the files and applies the patches of one step of an hx plan.

Usage, from the repository root: python3 hx-plan-step.py <plan.md> <step>
"""
import pathlib
import re
import subprocess
import sys

plan, step = sys.argv[1], sys.argv[2]
lines = pathlib.Path(plan).read_text(encoding="utf-8").split("\n")
marker = re.compile(r"<!-- hx:(file|patch) step=(\S+)(?: path=(\S+))? -->$")
blocks = []
i = 0
while i < len(lines):
    found = marker.match(lines[i])
    i += 1
    if not found or found.group(2) != step:
        continue
    fence = re.match(r"`{3,}", lines[i])
    if not fence:
        sys.exit(f"line {i + 1}: expected a code block after the marker")
    end = lines.index(fence.group(0), i + 1)  # the closing fence
    blocks.append((found.group(1), found.group(3), "\n".join(lines[i + 1 : end]) + "\n"))
    i = end + 1
if not blocks:
    sys.exit(f"no listing for step {step}")


def git_apply(text, *flags):
    command = ["git", "apply", "--whitespace=nowarn", *flags]
    return subprocess.run(command, input=text.encode(), capture_output=True)


# Every patch is checked before anything is written, so a step that cannot
# be applied changes nothing. (No two patches of a step touch the same file.)
for kind, _, text in blocks:
    if kind == "patch" and git_apply(text, "--check").returncode != 0:
        sys.exit(
            git_apply(text, "--check").stderr.decode()
            + f"step {step}: a patch does not apply; nothing was changed.\n"
            + "Was this step applied already, or was an earlier step skipped?"
        )
for kind, path, text in blocks:
    if kind == "file":
        path = pathlib.Path(path)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        print(f"wrote    {path}")
    else:
        result = git_apply(text)
        if result.returncode != 0:
            sys.exit(result.stderr.decode())
        print("patched  " + ", ".join(re.findall(r"^\+\+\+ b/(.*)$", text, re.M)))
```

Save the tool without retyping it. This command copies the block above into
a file:

```bash
sed -n '/^<!-- hx:tool -->$/,/^```$/p' docs/plans/PLAN-0002-hx-mac-clean.md \
  | sed '1,2d;$d' > /tmp/hx-plan-step.py
python3 -c 'import ast,sys; ast.parse(open("/tmp/hx-plan-step.py").read()); print("tool ok")'
```

Then every step that has an appendix is done like this, from the repository
root (`N` is the step number):

```bash
python3 /tmp/hx-plan-step.py docs/plans/PLAN-0002-hx-mac-clean.md N
make check
```

The tool prints one line per file it wrote or patched. Compare that list
with the file list of the step. Run it once per step: a patch does not apply
a second time. When a patch does not apply, the tool says so and stops
before it changes anything. If you need to start a step again, first discard
what it did:

```bash
git status --short            # look at what would be discarded
git checkout -- . && git clean -fd -- crates
```

If Python is not available, write the files by hand from the listings,
character for character, and make the changes the patches show.

### 2.2 When something does not match

| What you see | Likely cause | What to do |
|--------------|--------------|------------|
| The tool says a patch does not apply | The step was applied already, an earlier step was skipped, or the repository is not at the commit this plan builds on | `git log --oneline` and `git status --short`; compare with the list of steps. Do not edit the patch. |
| The test count after a step differs from the plan | A file of the step is missing, or two steps were applied before one gate | Compare the tool's output with the file list of the step. |
| Clippy reports a lint in code from a listing | A toolchain newer than Rust 1.100 | Make the smallest change that satisfies the lint, keep the behaviour, and list it in your report. |
| Cargo resolves `plist` to a version newer than 1.10.5 | A new release | Fine. Mention it in your report only if something fails. |
| Size tests fail (`>= 1 MiB` assertions) in the new tests **and** in existing `hx-clean` tests | The temporary directory is on a file system that compresses data; the tests write files of one repeated byte | Point `TMPDIR` at a directory on another file system and run the gate again. |
| A test that changes permissions is skipped | Running as root | Nothing. Those tests detect it and return early. |

## 3. Decisions already made

| Topic | Decision | Record |
|-------|----------|--------|
| Structure | New domain crate `hx-mac-clean`; it depends on external crates only. Command module `crates/hx/src/commands/mac_clean/`. | ADR-0001 |
| Shared terminal code | The mode table, prompt flow, spinner and text helpers move from `commands/clean` to `crates/hx/src/ui/`. Both commands use them. | ADR-0007 |
| What is offered | Five kinds: `leftover`, `cache`, `log`, `xcode`, `installer`. Fixed tables of locations below the home directory. | ADR-0006 |
| Leftovers | Name is a bundle identifier; no installed app of the same vendor (first two labels); the identifier is proven to be an app's; nothing of the vendor changed within the age limit. | ADR-0006 |
| Stale items | Untouched for at least `--older-than` (default `30d`) and at least `--min-size` (default `1M`). | ADR-0006 |
| Installed apps | `CFBundleIdentifier` of `*.app` up to four levels below an app directory, and of `*.app`, `*.appex`, `*.xpc` up to four levels inside each app. | ADR-0006 |
| Never offered | Symlinks, hidden entries, names starting with `com.apple.`, `org.cups.`, `org.python.`, `net.java.`, `com.oracle.`, names in the config's `ignore`, anything not completely readable. | ADR-0006 |
| Removal | Permanent deletion, at once, as in `hx clean`. No trash, no undo. Every path is checked again right before it is deleted. | ADR-0007 |
| Scope | One home directory. Nothing that needs root. | ADR-0007 |
| Platform | macOS uses `$HOME`, `/Applications`, `~/Applications`. Other systems require `--home` and `--apps`. | ADR-0007 |
| Interaction | Same as `hx clean`: all selected, checklist to untick, `--dry-run`, `--yes`, `--json`, no prompt unless all three standard streams are terminals. | ADR-0003, ADR-0007 |
| Version | This story is released as hx 0.2.0. | ADR-0002 |

Libraries. Only `plist` is new; the others are already in the workspace.

| Crate | Version | Used for |
|-------|---------|----------|
| `plist` | `1.10` (resolved to 1.10.5 on 2026-11-30) | reading `Info.plist`, XML or binary |
| `rayon` | `1.12` | measuring candidates in parallel |
| `serde`, `toml`, `serde_json` | as in the workspace | config section, JSON report |
| `thiserror`, `anyhow` | as in the workspace | errors in the library, errors in the binary |
| `clap`, `inquire`, `indicatif` | as in the workspace | flags, checklist, spinner |
| `assert_cmd`, `predicates`, `tempfile` | as in the workspace | tests |

## 4. Behaviour contract

### 4.1 Command line

```
hx [--config <FILE>] mac-clean [--kind <KIND>[,<KIND>]...] [--older-than <AGE>]
                               [--min-size <SIZE>] [--home <DIR> --apps <DIR>...]
                               [--dry-run | --yes] [--json]
```

| Flag | Behaviour |
|------|-----------|
| `--kind <KIND>` | Search only these kinds: `leftover`, `cache`, `log`, `xcode`, `installer`. Comma-separated, and repeatable. Default: every kind the config does not disable. A kind named here is searched even when the config disables it. An unknown kind is a usage error. |
| `--older-than <AGE>` | Age limit for every kind. Default `30d`. Same syntax as in `hx clean`: a whole number and `d`, `w`, `m` (30 days) or `y` (365 days). `0d` removes the limit. |
| `--min-size <SIZE>` | Size limit for `cache`, `log`, `xcode` and `installer`. Default `1M`. A whole number of bytes, or a whole number followed by `K`, `M` or `G` (KiB, MiB, GiB). Upper case only. `0` lists every size. Leftovers ignore it. |
| `--home <DIR>` | The home directory to scan. Requires `--apps` (clap `requires`). |
| `--apps <DIR>` | A directory to search for installed apps. Repeatable. When given, it replaces `/Applications`, `~/Applications` and the config's `app_dirs`. |
| `--dry-run`, `-n` | List only. Conflicts with `--yes`. |
| `--yes`, `-y` | Delete everything listed without asking. |
| `--json` | One JSON object on stdout instead of the table. Requires `--dry-run` or `--yes`. Added in step 10. |
| `--agents-help` | Global flag, exists already. `hx mac-clean --agents-help` prints only the mac-clean section. |

### 4.2 Pipeline of `hx mac-clean`

1. **Resolve the mode** with the shared table (`ui::mode::resolve_mode`, the
   same table as `hx clean`):

   | `--dry-run` | `--yes` | `--json` | all terminals | Result |
   |---|---|---|---|---|
   | yes | | any | any | dry run |
   | | yes | any | any | delete all |
   | | | yes | any | usage error: `--json requires --dry-run or --yes` |
   | | | | no | usage error: `not running in a terminal: pass --dry-run to list or --yes to delete without asking` |
   | | | | yes | interactive |

2. **Resolve the directories** (`commands/mac_clean/dirs.rs`):

   | `--home` | Running on macOS | Home directory | App directories |
   |---|---|---|---|
   | given | either | `--home` | `--apps` only |
   | not given | yes | `$HOME` | `--apps` if given; otherwise `/Applications`, `$HOME/Applications`, then the config's `app_dirs` |
   | not given | yes, `$HOME` unset or empty | usage error: `HOME is not set: pass --home <DIR> and --apps <DIR>` | |
   | not given | no | usage error: `hx mac-clean scans a macOS home directory: on this system pass --home <DIR> and --apps <DIR>` | |

   Usage errors of steps 1 and 2 are raised with `cli::usage_error`, so they
   exit with code 2.
3. **Read the config section** `[mac-clean]` (4.9). An invalid section is a
   runtime failure (exit 1), even when `--kind` makes `disable` irrelevant.
   The kinds to search are those named with `--kind`, otherwise the enabled
   ones; in the order `leftover`, `cache`, `log`, `xcode`, `installer`, each
   once.
4. **Check the directories.** The home directory is canonicalised; failure
   is `error: cannot scan DIR: REASON` (exit 1). A home directory without a
   `Library` directory is `error: cannot scan DIR: it has no Library
   directory, so it is not a macOS home directory` (exit 1). Every directory
   given with `--apps` must be readable: `error: cannot read app directory
   DIR: REASON` (exit 1). Default app directories may be missing.
5. **Find the installed apps** (`hx_mac_clean::discover_apps`).
6. **Scan** (`hx_mac_clean::scan`, section 4.4). The result is sorted by
   size, largest first; ties by path.
7. **Report** (4.3 or 4.7), then **select** according to the mode (4.5),
   then **delete** the selection in the listed order, continuing after a
   failure (4.6).

### 4.3 Human output

Standard output carries the table and the summary lines. Standard error
carries notes, warnings, errors, prompts and spinners.

Table: one header line, one line per item, then an empty line. The same row
strings are reused as the checklist entries.

```
      SIZE  KIND       MODIFIED     PATH
   3.0 MiB  xcode      1 year ago   ~/Library/Developer/Xcode/DerivedData/App-abc
   4.0 KiB  leftover   1 month ago  ~/Library/Preferences/com.gone.editor.plist
     512 B  installer  unknown      /Volumes/x/Downloads/a.dmg
```

- Row format: `format!("{size:>10}  {kind:<kw$}  {modified:<mw$}  {path}")`.
  `kw` and `mw` are the longest value in that column, header included.
- `size`: `hx_core::human::format_size`. `kind`: `Kind::name()`.
- `modified`: `RenderContext::age` (`3 days ago`, `unknown`).
- `path`: `hx_core::human::display_path` with the scanned home directory as
  home and no current directory, so paths read `~/Library/...` also when
  `--home` names another directory.

Lines after the table, exact text. `N items` is `1 item` for one.

| When | Stream | Text |
|------|--------|------|
| nothing to list | stdout | `Nothing to clean.` (no table is printed) |
| always, if there are rows | stdout | `Found N items (SIZE).` |
| dry run | stdout | `Dry run: nothing deleted.` |
| user declined, cancelled, or unticked everything | stdout | `Nothing deleted.` |
| after deleting, no failures | stdout | `Deleted N items (SIZE).` |
| after deleting, some failures | stdout | `Deleted N items (SIZE); F failed.` |
| `leftover` was to be searched but no app was found | stderr | `warning: no apps found in DIR, DIR; leftovers of uninstalled apps were not searched` |
| leftovers were held back by the age limit | stderr | `note: held back N leftovers: files of the same vendor changed in the last D days (--older-than 0d lists them)` |
| something could not be read | stderr | `warning: left out N items that could not be read; on macOS the terminal may need Full Disk Access` |
| a deletion failed | stderr | `error: cannot delete PATH: REASON` |

The warning, the note and the second warning are printed in that order,
after the `Found` line (or after `Nothing to clean.`) and before any prompt
or deletion. `D` is the age limit in whole days. `SIZE` in the `Deleted`
lines is the sum of the sizes of the items that were actually deleted.

### 4.4 What is listed

ADR-0006 specifies this; `crates/hx-mac-clean/src/scan.rs` in Appendix F
implements it. In short:

- **Locations** are fixed tables in `locations.rs`: nine leftover locations
  and eight stale locations, all relative to the home directory.
- **Candidates** are the entries directly inside a location, except
  symlinks, hidden entries, protected names and ignored names. A location
  that is missing or is a symlink has no candidates.
- **Leftover**: the name holds a bundle identifier (location suffix
  removed); no installed app shares its vendor; the identifier has an entry
  in a location that proves an app; nothing of the vendor changed within the
  age limit. Offered at any size.
- **Stale**: an entry of a stale location that is not a leftover candidate;
  untouched for the age limit; at least the size limit.
- **Size and age** come from one walk per candidate (`survey.rs`): disk
  usage, and the newest modification time of the entry and everything in
  it, directories included.
- **Not searched for leftovers** when the kind is not wanted or no installed
  app was found. **No leftover offered** when a leftover location cannot be
  listed. **A candidate that cannot be read completely** is left out and
  reported; if it has an identifier, its whole vendor is held back.

### 4.5 Selection

Identical to `hx clean`, through the shared `ui::prompt::select`. Only the
noun and the checklist title differ.

- **Dry run**: nothing is selected.
- **Delete all** (`--yes`): everything listed is selected.
- **Interactive**:
  1. `Delete all N items (SIZE)? [y]es / [e]dit selection / [N]o: ` on
     stderr. `y`/`yes` selects everything, `e`/`edit` opens the checklist,
     anything else cancels.
  2. Checklist titled `Select items to delete`, every row ticked, page size
     15. Esc cancels. Ctrl-C exits with code 130 and deletes nothing.
     Confirming with nothing ticked is a cancel.
  3. `Delete N items (SIZE)? [y/N]: ` for the ticked rows.

A cancel prints `Nothing deleted.` and exits 0.

### 4.6 Deleting

ADR-0007 specifies this; `crates/hx-mac-clean/src/delete.rs` in Appendix G
implements it.

- `hx_mac_clean::delete(home, path)` removes one item for good: a file with
  `fs::remove_file`, a directory with `fs::remove_dir_all`. Symlinks inside
  a directory are removed, not followed.
- Before it removes anything it checks the path again, without relying on
  the scan: the path must be `<home>/<location>/<name>` for one of the
  locations in `locations.rs` (compared component by component, so `..`
  never passes); the name must be neither hidden nor protected; the path
  must not be a symlink. Otherwise it returns an error and deletes nothing.
- A failed deletion is printed and counted, and the next item is tried. A
  directory whose deletion failed half-way can be partly gone; it still
  counts as failed, and its size is not added to the `Deleted` total.
- Nothing else is created, moved or written: no Trash, no log, no state.

### 4.7 JSON report

With `--json`, stdout carries exactly one pretty-printed JSON object followed
by a newline, and no table, summary, note or warning is printed anywhere.
Fatal errors still go to stderr with exit code 1. When nothing is found the
report is still printed, with an empty `items` array.

```json
{
  "schema_version": 1,
  "dry_run": false,
  "home": "/Users/u",
  "app_dirs": ["/Applications", "/Users/u/Applications"],
  "apps_found": 87,
  "kinds": ["leftover", "cache", "log", "xcode", "installer"],
  "leftovers_searched": true,
  "items": [
    {
      "path": "/Users/u/Library/Application Support/com.example.Editor",
      "kind": "leftover",
      "bundle_id": "com.example.Editor",
      "size_bytes": 734003200,
      "last_modified_unix": 1767900000,
      "age_days": 371,
      "status": "deleted",
      "error": null
    }
  ],
  "warnings": [
    { "path": "/Users/u/Library/Containers/com.example.Old", "message": "unreadable entries: 2" }
  ],
  "summary": { "found": 1, "found_bytes": 734003200, "deleted": 1, "deleted_bytes": 734003200, "failed": 0, "fresh_leftovers": 0 }
}
```

| Field | Type | Meaning |
|-------|------|---------|
| `schema_version` | integer | Always `1`. |
| `dry_run` | boolean | `true` with `--dry-run`, `false` with `--yes`. |
| `home` | string | The canonical home directory that was scanned. |
| `app_dirs` | string array | The app directories, as resolved in 4.2 step 2. |
| `apps_found` | integer | Bundles with an identifier found in them. |
| `kinds` | string array | The kinds that were searched. |
| `leftovers_searched` | boolean | `false` when `leftover` is not among `kinds` or `apps_found` is 0. |
| `items[].path` | string | Absolute path (lossy UTF-8). |
| `items[].kind` | string | One of the five kinds. |
| `items[].bundle_id` | string or null | The identifier of a leftover, as written in its name. |
| `items[].size_bytes` | integer | Disk usage. |
| `items[].last_modified_unix`, `.age_days` | integer or null | As in the `hx clean` report. For a leftover, the vendor's newest time. |
| `items[].status` | string | `would_delete` in a dry run; otherwise `deleted` or `failed`. |
| `items[].error` | string or null | The failure message when `failed`. |
| `warnings[]` | objects | What could not be read: `path`, `message`. |
| `summary` | object | `found`, `found_bytes`, `deleted`, `deleted_bytes`, `failed`, and `fresh_leftovers`: the number of leftovers held back by the age limit. |

### 4.8 Exit codes

| Code | When |
|------|------|
| 0 | Success: deleted, dry run, nothing to clean, declined or cancelled. |
| 1 | Runtime failure: invalid config, home directory missing or without `Library`, unreadable `--apps` directory, at least one deletion failed. |
| 2 | Invalid invocation: clap errors (unknown kind, bad age or size, `--home` without `--apps`, `--dry-run` with `--yes`) and the usage errors of 4.2. |
| 130 | Ctrl-C in the checklist. |

### 4.9 Config file

A new section in the existing config file. Unknown keys are errors.

```toml
[mac-clean]
disable = ["installer"]                      # kinds that are not searched
ignore = ["com.example.tool", "Homebrew"]    # entry names that are never listed
app_dirs = ["/Volumes/Data/Applications"]    # more directories with installed apps
```

Validation, done on every run by `MacCleanConfig::enabled_kinds`:

- every name in `disable` is a kind (the error lists the valid names);
- every `ignore` entry is non-empty and contains no `/`;
- every `app_dirs` entry is an absolute path.

An `ignore` entry matches an entry name that equals it, or that starts with
it followed by a dot; letter case does not matter.

In the root `Config` struct the field is `mac_clean` with
`#[serde(default, rename = "mac-clean")]`.

## 5. Steps

### 5.0 Gate for every commit

Run from the workspace root. It must succeed and print no warnings,
including Cargo's unused-dependency warnings.

```bash
make check        # cargo fmt --all --check, clippy -D warnings, cargo test --workspace
```

Each step names the number of tests that must pass after it. Count them
with:

```bash
cargo test --workspace 2>&1 | awk '/^test result:/ {n += $4} END {print n, "tests passed"}'
```

Before step 1 the count is 102. A different number after a step means a file
is missing, or a step was skipped or applied twice.

### 5.1 Target layout

New files are marked `+`, changed files `~`, the moved file `>`.

```
  Cargo.toml                          ~ plist, hx-mac-clean; version 0.2.0
  Cargo.lock                          ~
  README.md                           ~ section on hx mac-clean
  AGENTS.md                           ~ layout, test rule, scope
  CHANGELOG.md                        ~
  docs/adrs/0006-…, 0007-…            + (step 0)
  docs/plans/PLAN-0002-hx-mac-clean.md    + this file (step 0)
  crates/
    hx-core/src/human.rs              ~ parse_size
    hx-mac-clean/                     + the whole crate
      Cargo.toml
      src/
        lib.rs                        re-exports
        model.rs                      Kind, Item, ScanWarning
        bundle_id.rs                  BundleId, vendor_of
        locations.rs                  the location tables, protected names
        apps.rs                       InstalledApps, discover_apps()
        survey.rs                     survey(), is_older_than()
        scan.rs                       scan(), ScanOptions, Scan, is_ignored()
        delete.rs                     delete(), DeleteError
        config.rs                     MacCleanConfig
    hx/
      Cargo.toml                      ~ hx-mac-clean
      agents-help/
        overview.md                   ~ one table row
        mac-clean.md                  +
      src/
        main.rs                       ~ mod ui; dispatch
        cli.rs                        ~ MacCleanArgs
        config.rs                     ~ mac_clean section
        meta/agents_help.rs           ~ Topic::MacClean, tests
        ui/                           + shared by commands
          mod.rs
          mode.rs                     Mode, resolve_mode, all_terminals
          prompt.rs                   > from commands/clean/prompt.rs; Wording added
          progress.rs                 spinner
          text.rs                     RenderContext, plural
        commands/
          mod.rs                      ~
          clean/mod.rs, render.rs     ~ use ui; no behaviour change
          mac_clean/                  +
            mod.rs                    run(): the pipeline of 4.2
            dirs.rs                   which home and app directories
            render.rs                 table rows and summary lines
            report.rs                 Outcome, Summary, JSON report
      tests/
        mac_clean.rs                  + end-to-end tests
```

### Step 0: commit the design documents

Check the starting point. Every command must agree with its comment.

```bash
cargo --version                # cargo 1.100.x
git status --short             # nothing, or only the three new files under docs/
git diff --stat ec75aba -- crates Cargo.toml Cargo.lock Makefile README.md AGENTS.md CHANGELOG.md
                               # prints nothing: the code is as this plan expects
make check                     # passes; 102 tests
```

If the `git diff` prints anything, the repository has changed since this
plan was written. Stop and ask: the patches in the appendices would not
apply.

If `git status` shows the files under `docs/` as untracked, commit them,
unchanged:

Commit: `docs: add ADRs and the US-02 plan`

Then save the step tool as shown in section 2.1.

### Step 1: size parsing in `hx-core`

`--min-size` needs to parse `500K`, `1M`, `2G`. The parser sits next to
`parse_age` in `crates/hx-core/src/human.rs`.

- Changed: `crates/hx-core/src/human.rs` (function `parse_size`, error type
  `ParseSizeError`, two tests).
- Apply: Appendix A, tool step `1`.
- Tests after this step: 104.

Commit: `feat(core): parse human-readable sizes`

### Step 2: shared terminal code

A pure move. `hx clean` keeps every word of its output, and the code keeps
its names (`Mode::DeleteAll`, `Selection::Delete`). The pieces both commands
need move to `crates/hx/src/ui/`:

| From `commands/clean` | To | Change |
|---|---|---|
| `Mode`, `resolve_mode`, `all_terminals` and their five tests in `mod.rs` | `ui/mode.rs` | none |
| `spinner` in `mod.rs` | `ui/progress.rs` | none |
| `RenderContext`, `plural`, `modified` in `render.rs` | `ui/text.rs` | `modified` is now the method `RenderContext::age`. |
| all of `prompt.rs` | `ui/prompt.rs` | `select` takes the sizes of the rows instead of artifacts. `TerminalPrompter` holds a `Wording`: the nouns and the checklist title, so that `hx mac-clean` can ask about "items". |

Do the move with git first, so the file keeps its history, then apply:

```bash
mkdir -p crates/hx/src/ui
git mv crates/hx/src/commands/clean/prompt.rs crates/hx/src/ui/prompt.rs
python3 /tmp/hx-plan-step.py docs/plans/PLAN-0002-hx-mac-clean.md 2
make check
```

- New: `crates/hx/src/ui/mod.rs`, `mode.rs`, `progress.rs`, `text.rs`.
- Moved and changed: `crates/hx/src/ui/prompt.rs`.
- Changed: `crates/hx/src/commands/clean/mod.rs`,
  `crates/hx/src/commands/clean/render.rs`, `crates/hx/src/main.rs`.
- Apply: Appendix B, tool step `2`.
- Check: `crates/hx/tests/clean.rs` is untouched and its 21 tests pass.
- Tests after this step: 107.

Commit: `refactor(cli): share mode, prompt, progress and text helpers between commands`

### Step 3: the `hx-mac-clean` crate: kinds, identifiers, locations

The crate starts with the values everything else uses.

- `model.rs`: `Kind` (with `ALL`, `name`, `from_name`, `names`), `Item`,
  `ScanWarning`.
- `bundle_id.rs`: `BundleId::parse` and `vendor_of` (ADR-0006, "Identifier").
- `locations.rs`: `LEFTOVER_LOCATIONS`, `STALE_LOCATIONS`,
  `PROTECTED_PREFIXES`, `is_protected`.

The crate has no dependencies yet. The workspace picks it up through
`members = ["crates/*"]`; the root `Cargo.toml` does not change in this step.

- New: `crates/hx-mac-clean/Cargo.toml`, `src/lib.rs`, `src/model.rs`,
  `src/bundle_id.rs`, `src/locations.rs`.
- Apply: Appendix C, tool step `3`.
- Tests after this step: 116.

Commit: `feat(mac-clean): add kinds, bundle identifiers and scan locations`

### Step 4: installed apps

`discover_apps(dirs)` reads `CFBundleIdentifier` from the `Info.plist` of
every app and nested bundle (ADR-0006, "Installed apps") and keeps the
vendors. This step adds the `plist` crate; the build downloads it and its
dependencies (`base64`, `quick-xml`, `time` and a few more). If there is no
network, stop and report.

- New: `crates/hx-mac-clean/src/apps.rs`.
- Changed: root `Cargo.toml` (`plist = "1.10"`),
  `crates/hx-mac-clean/Cargo.toml`, `crates/hx-mac-clean/src/lib.rs`.
- Apply: Appendix D, tool step `4`.
- Tests after this step: 123.

Commit: `feat(mac-clean): find installed apps by bundle identifier`

### Step 5: size and age of a tree

`survey(path)` walks a file or directory once and returns disk usage, the
newest modification time, and how many entries it could not read.
`is_older_than` is the age test. The eight lines that turn metadata into disk
usage repeat what `hx-clean` has: domain crates do not share code
(ADR-0001), and this is too small to move.

The test helper `age_tree` sets modification times on files **and
directories**. It opens the path read-only and calls `File::set_modified`,
which works for directories on Unix.

- New: `crates/hx-mac-clean/src/survey.rs`.
- Changed: `crates/hx-mac-clean/src/lib.rs`.
- Apply: Appendix E, tool step `5`.
- Tests after this step: 131.

Commit: `feat(mac-clean): measure the size and age of a tree`

### Step 6: the scan

`scan(home, apps, opts)` is the heart of the command: it lists the
locations, decides what is a leftover and what is stale, measures the
candidates in parallel with `rayon`, and returns the items sorted. Read the
listing and ADR-0006 side by side once; the tests name each rule.

- New: `crates/hx-mac-clean/src/scan.rs`.
- Changed: `crates/hx-mac-clean/Cargo.toml` (`rayon`),
  `crates/hx-mac-clean/src/lib.rs`.
- Apply: Appendix F, tool step `6`.
- Tests after this step: 147.

Commit: `feat(mac-clean): scan for leftovers and stale items`

### Step 7: deletion

`delete(home, path)` removes one confirmed item for good (section 4.6). It
does not trust its caller: it accepts only a path that is an entry of a
known location below the home directory, with a name that is neither hidden
nor protected, and that is not a symlink. The tests cover each refusal.

Like every test in this plan, the tests of this step delete only inside
`tempfile` directories.

- New: `crates/hx-mac-clean/src/delete.rs`.
- Changed: `crates/hx-mac-clean/Cargo.toml` (`thiserror`),
  `crates/hx-mac-clean/src/lib.rs`.
- Apply: Appendix G, tool step `7`.
- Tests after this step: 154.

Commit: `feat(mac-clean): delete confirmed items`

### Step 8: the config section

`MacCleanConfig` is the `[mac-clean]` section (4.9). It is wired into the
root config in step 9, when the binary starts to depend on this crate.

- New: `crates/hx-mac-clean/src/config.rs`.
- Changed: `crates/hx-mac-clean/Cargo.toml` (`serde`; dev-dependency
  `toml`), `crates/hx-mac-clean/src/lib.rs`.
- Apply: Appendix H, tool step `8`.
- Tests after this step: 159.

Commit: `feat(mac-clean): add the mac-clean config section`

### Step 9: the command, with `--dry-run`, `--yes` and the prompt

Everything of section 4 except `--json`.

- New: `crates/hx/src/commands/mac_clean/mod.rs` (the pipeline),
  `dirs.rs`, `render.rs`, `report.rs` (for now only `Outcome` and
  `Summary`), `crates/hx/agents-help/mac-clean.md`,
  `crates/hx/tests/mac_clean.rs`.
- Changed: root `Cargo.toml` and `crates/hx/Cargo.toml` (`hx-mac-clean`),
  `crates/hx/src/cli.rs`, `main.rs`, `config.rs`, `commands/mod.rs`,
  `meta/agents_help.rs`, `crates/hx/agents-help/overview.md`,
  `CHANGELOG.md`.
- Apply: Appendix I, tool step `9`.
- Tests after this step: 192.

Things to know:

- The unit tests in `meta/agents_help.rs` now also fail when `mac-clean.md`
  misses a long flag of the command, a kind, a location or a protected
  prefix. That is why the documentation is part of this step.
- The interactive prompt cannot be driven by `assert_cmd`; its logic is
  covered by the tests in `ui/prompt.rs`. Section 6.2 has the manual check.
- One end-to-end test (`other_systems_need_the_home_flag`) is compiled only
  off macOS, because on a Mac it would scan the real home directory.

Try it by hand, on a fixture only. The script in section 6.1 builds one:
run it up to and including the line that defines `mc()`, then call `mc`
with the flags you want to see.

Commit: `feat(cli): add hx mac-clean with --dry-run and --yes`

### Step 10: `--json`

Adds the flag, the report types, the JSON section of the agent reference,
six end-to-end tests and two unit tests.

- Rewritten: `crates/hx/src/commands/mac_clean/report.rs` (adds `Report`,
  `ReportInput` and the entry types; `Summary` now derives `Serialize`).
- Changed: `crates/hx/src/cli.rs`, `crates/hx/src/commands/mac_clean/mod.rs`,
  `crates/hx/agents-help/mac-clean.md`, `crates/hx/tests/mac_clean.rs`,
  `CHANGELOG.md`.
- Apply: Appendix J, tool step `10`.
- Tests after this step: 200.

Commit: `feat(cli): add --json report to hx mac-clean`

### Step 11: README and AGENTS.md

- Changed: `README.md` (a section `hx mac-clean` before `Other flags`),
  `AGENTS.md` (project description, layout, the agent-help test list, a
  testing rule for `hx mac-clean`, the new commit scope `mac-clean`).
- Apply: Appendix K, tool step `11`.
- Tests after this step: 200.

Commit: `docs: describe hx mac-clean in the README and AGENTS.md`

### Step 12: release 0.2.0

By hand; there is no appendix.

1. In the root `Cargo.toml`, change `version = "0.1.0"` to
   `version = "0.2.0"`.
2. In `CHANGELOG.md`, insert a heading for the release between
   `## [Unreleased]` and the `### Added` that follows it, with today's date
   (`date +%F`). The top of the file then reads:

   ```markdown
   ## [Unreleased]

   ## [0.2.0] - YYYY-MM-DD

   ### Added

   - `hx mac-clean` looks through a macOS home directory for leftovers of apps
   ```

3. `make check` (this also updates the four `version` lines of the workspace
   crates in `Cargo.lock`). Tests after this step: 200.
4. Check: `cargo run -q -p hx -- --version` prints `hx 0.2.0`, and
   `cargo run -q -p hx -- --changelog | sed -n 1p` prints the new heading.
   (Not `| head -1`: hx does not handle a closed pipe yet and would add an
   error line.)

The commit contains only `Cargo.toml`, `CHANGELOG.md` and `Cargo.lock`.

Commit: `release: hx 0.2.0`

## 6. Acceptance

### 6.1 Script

Run after step 12 and include the output in your report. It only touches a
temporary directory. It works with GNU and BSD `touch`.

```bash
cargo build --release
HX=$PWD/target/release/hx
T=$(mktemp -d)
H="$T/home"; L="$H/Library"
mkdir -p "$L/Preferences" "$L/Saved Application State/com.gone.editor.savedState" \
  "$L/Application Support/com.gone.editor" "$L/Application Support/com.kept.player" \
  "$L/Application Support/io.tool.cli" "$L/Caches/com.kept.player" "$L/Caches/tiny" \
  "$L/Caches/com.apple.Safari" "$L/Logs/OldApp" \
  "$L/Developer/Xcode/DerivedData/Proj-abc" "$H/Downloads" \
  "$T/apps/Player.app/Contents"
echo prefs > "$L/Preferences/com.gone.editor.plist"
echo prefs > "$L/Preferences/com.kept.player.plist"
echo state > "$L/Saved Application State/com.gone.editor.savedState/windows.plist"
head -c 65536 /dev/urandom > "$L/Application Support/com.gone.editor/data.db"
echo data > "$L/Application Support/com.kept.player/library.db"
echo 'key = 1' > "$L/Application Support/io.tool.cli/config.toml"
head -c 2097152 /dev/urandom > "$L/Caches/com.kept.player/blob"
head -c 2097152 /dev/urandom > "$L/Caches/com.apple.Safari/blob"
echo x > "$L/Caches/tiny/blob"
head -c 2097152 /dev/urandom > "$L/Logs/OldApp/app.log"
head -c 3145728 /dev/urandom > "$L/Developer/Xcode/DerivedData/Proj-abc/build.o"
head -c 2097152 /dev/urandom > "$H/Downloads/Editor-1.0.dmg"
echo notes > "$H/Downloads/notes.txt"
printf '%s\n' '<?xml version="1.0" encoding="UTF-8"?>' '<plist version="1.0">' '<dict>' \
  '<key>CFBundleIdentifier</key>' '<string>com.kept.player</string>' '</dict>' '</plist>' \
  > "$T/apps/Player.app/Contents/Info.plist"
# Make everything created so far 400 days old, directories included.
if touch -d '400 days ago' "$T/apps" 2>/dev/null; then          # GNU touch (Linux)
  find "$H" -depth -exec touch -d '400 days ago' {} +
else                                                            # BSD touch (macOS)
  find "$H" -depth -exec touch -t "$(date -v-400d +%Y%m%d%H%M)" {} +
fi
# Created after the ageing, so it is fresh.
mkdir -p "$L/Caches/fresh-tool"
head -c 2097152 /dev/urandom > "$L/Caches/fresh-tool/blob"

export XDG_CONFIG_HOME="$T/config"; unset HX_CONFIG
mc() { "$HX" mac-clean --home "$H" --apps "$T/apps" "$@"; }

$HX --version                                   # hx 0.2.0
$HX --changelog | sed -n 1p                     # ## [0.2.0] - ...
$HX --agents-help | grep -c '^## hx'            # 2
$HX mac-clean --agents-help | sed -n 1p         # ## hx mac-clean
mc --dry-run                                    # 7 rows, paths as ~/...
mc --dry-run --kind leftover                    # the 3 com.gone.editor rows
mc --dry-run --older-than 0d --min-size 0 | tail -2    # Found 9 items
mc --dry-run --json | python3 -m json.tool > /dev/null && echo json-ok
mc < /dev/null; echo "exit=$?"                  # usage error, exit=2
"$HX" mac-clean --home "$T/apps" --apps "$T/apps" --dry-run; echo "exit=$?"   # no Library, exit=1
mc --kind log --yes                             # Deleted 1 item
test ! -e "$L/Logs/OldApp" && test -d "$L/Logs" && echo delete-ok
mc --yes | tail -1                              # Deleted 6 items
test -e "$L/Application Support/io.tool.cli/config.toml" && test -e "$L/Caches/fresh-tool/blob" \
  && test -e "$L/Caches/com.apple.Safari/blob" && test -e "$H/Downloads/notes.txt" \
  && test -e "$L/Preferences/com.kept.player.plist" \
  && test ! -e "$L/Preferences/com.gone.editor.plist" && test ! -e "$H/.Trash" && echo kept-ok
mc --dry-run                                    # Nothing to clean.
rm -rf "$T"
```

Expected output. Sizes differ a little between file systems.

```
hx 0.2.0
## [0.2.0] - 2026-11-30
2
## hx mac-clean
      SIZE  KIND       MODIFIED    PATH
   3.0 MiB  xcode      1 year ago  ~/Library/Developer/Xcode/DerivedData/Proj-abc
   2.0 MiB  installer  1 year ago  ~/Downloads/Editor-1.0.dmg
   2.0 MiB  cache      1 year ago  ~/Library/Caches/com.kept.player
   2.0 MiB  log        1 year ago  ~/Library/Logs/OldApp
  64.0 KiB  leftover   1 year ago  ~/Library/Application Support/com.gone.editor
   4.0 KiB  leftover   1 year ago  ~/Library/Preferences/com.gone.editor.plist
   4.0 KiB  leftover   1 year ago  ~/Library/Saved Application State/com.gone.editor.savedState

Found 7 items (9.1 MiB).
Dry run: nothing deleted.
      SIZE  KIND      MODIFIED    PATH
  64.0 KiB  leftover  1 year ago  ~/Library/Application Support/com.gone.editor
   4.0 KiB  leftover  1 year ago  ~/Library/Preferences/com.gone.editor.plist
   4.0 KiB  leftover  1 year ago  ~/Library/Saved Application State/com.gone.editor.savedState

Found 3 items (72.0 KiB).
Dry run: nothing deleted.
Found 9 items (11.1 MiB).
Dry run: nothing deleted.
json-ok
error: not running in a terminal: pass --dry-run to list or --yes to delete without asking

Usage: hx [OPTIONS] [COMMAND]

For more information, try '--help'.
exit=2
error: cannot scan /tmp/tmp.83qtgN4Ftq/apps: it has no Library directory, so it is not a macOS home directory
exit=1
      SIZE  KIND  MODIFIED    PATH
   2.0 MiB  log   1 year ago  ~/Library/Logs/OldApp

Found 1 item (2.0 MiB).
Deleted 1 item (2.0 MiB).
delete-ok
Deleted 6 items (7.1 MiB).
kept-ok
Nothing to clean.
```

### 6.2 Manual check of the interactive path

For whoever has a real terminal (any Unix; the automated tests cannot
provide one). Build the fixture by running the script in 6.1 up to and
including the line that defines `mc()`, then:

1. `mc`, press Enter: prints `Nothing deleted.`, everything stays.
2. `mc`, answer `e`: a checklist appears with all seven rows ticked. Untick
   one with Space, press Enter, answer `y`: only the ticked ones are
   deleted, and the `Deleted` line shows their count.
3. Recreate the fixture. `mc`, answer `e`, press Esc: `Nothing deleted.`
4. `mc`, answer `e`, press Ctrl-C: nothing is deleted and `echo $?` prints
   `130`.
5. `mc`, answer `y`: all seven are deleted.

### 6.3 Checks on a real Mac

For the owner, not for the implementer. None of this can run on Linux.
Deletion is permanent, so make the first real run with a current backup.

1. `hx mac-clean --dry-run` on the real home directory. Read the `leftover`
   rows: is each one really from an app that is gone? Anything that is not
   goes into `ignore`, or its app's folder into `app_dirs`, and is worth
   reporting as a false positive of ADR-0006.
2. The same in a terminal **without** Full Disk Access: note the warnings
   about unreadable items.
3. `hx mac-clean --kind log` and confirm one small item you can lose. It is
   gone at once and is not in the Trash.
4. A leftover in `~/Library/Containers`: deleting it may fail without Full
   Disk Access. The failure must be reported per item, with exit code 1.

## 7. Out of scope

Considered and deliberately left out of this story. Do not build them now.

- Moving to the Trash instead of deleting; a `--trash` flag; undo.
- Extra confirmation for leftovers, or keeping them out of `--yes`.
- Anything outside one home directory or needing root: `/Library/Caches`,
  `/private/var/log`, `/private/var/folders`, other users.
- More leftover sources: group containers, launch agents and daemons,
  `Preferences/ByHost`, `Library/Cookies`, data stored under an app's
  display name, package receipts.
- Asking Spotlight or Launch Services which apps are installed; checking
  whether an app is running.
- Developer caches outside `~/Library` (`~/.npm`, `~/.cargo/registry`,
  `~/.gradle`, `~/.cache`), Docker data, Homebrew's own cleanup, unavailable
  simulators (`xcrun simctl delete unavailable`), Xcode archives, iOS device
  backups, Time Machine snapshots, `.DS_Store` files, language packs.
- Choosing single items from the command line; `--exclude`; sort options;
  colours.
- Stopping the walk of an item early once it is known to be fresh; walking
  one item in parallel.
- Windows and a Linux counterpart (`~/.cache`).

Open points for the owner, not for the implementer:

- **Deletion is permanent and leftovers are a heuristic.** Decided on
  2026-11-30 (ADR-0007). A wrong guess among the leftovers is lost data;
  caches, logs and Xcode files come back by themselves. The detection rules
  are conservative for that reason, the prompt defaults to "no", and the
  documentation says to read the list. Two cheap extra guards were
  considered and not built: keeping `leftover` out of `--yes` unless it is
  named with `--kind`, and a separate question for leftovers in the prompt.
  Either is a small change to `commands/mac_clean/mod.rs` if you want it.
- **The 30-day limit also holds back fresh leftovers.** Right after you
  uninstall an app, `hx mac-clean` lists nothing of it and prints a note;
  `hx mac-clean --kind leftover --older-than 0d` lists it.
- **One installed app protects its whole vendor.** While any `com.microsoft`
  app is installed, no `com.microsoft.*` leftover is offered. This is the
  main source of missed leftovers, and of safety.
- **An app kept outside `/Applications` and unused for a month looks
  uninstalled.** Its data would be offered for deletion. `app_dirs` and
  `ignore` in the config file are the remedies; section 6.3, check 1, is
  where you would see it.
- **Step 2 touches `hx clean`.** It is a move of code with unchanged tests
  and unchanged names, but it is the one step that can break the existing
  command.
- **`hx clean` prints some OS errors twice.** Found while writing this
  plan, not part of it: `hx clean /missing --dry-run` ends in `No such file
  or directory (os error 2): No such file or directory (os error 2)`.
  `ScanError::InvalidRoot` in `hx-clean` and `ConfigError::Read` in `hx-core`
  put `{source}` in their message and also report it as the error's source,
  and `main` prints the whole chain. The new code avoids the pattern
  (see the comment on `DeleteError`). Fixing the two old ones is a separate
  `fix` commit with its own tests.
- The Helix editor also installs a binary named `hx` (unchanged from PLAN-0001).

---

## Appendix A. Step 1: `parse_size`

Patch for `crates/hx-core/src/human.rs`:

<!-- hx:patch step=1 -->
```diff
diff --git a/crates/hx-core/src/human.rs b/crates/hx-core/src/human.rs
index 5b44962..913491c 100644
--- a/crates/hx-core/src/human.rs
+++ b/crates/hx-core/src/human.rs
@@ -68,6 +68,34 @@ pub fn parse_age(text: &str) -> Result<Duration, ParseAgeError> {
     Ok(Duration::from_secs(seconds))
 }
 
+/// A size string that is not a whole number of bytes, or a whole number
+/// followed by `K`, `M` or `G`.
+#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
+#[error(
+    "invalid size \"{0}\": expected a whole number of bytes, or a whole number \
+     followed by K, M or G, for example 500K, 1M or 2G"
+)]
+pub struct ParseSizeError(pub String);
+
+/// Parses `4096` (bytes), `500K` (KiB), `1M` (MiB) or `2G` (GiB).
+pub fn parse_size(text: &str) -> Result<u64, ParseSizeError> {
+    let error = || ParseSizeError(text.to_string());
+    let (number, multiplier): (&str, u64) = match text.as_bytes().last() {
+        Some(b'K') => (&text[..text.len() - 1], 1 << 10),
+        Some(b'M') => (&text[..text.len() - 1], 1 << 20),
+        Some(b'G') => (&text[..text.len() - 1], 1 << 30),
+        _ => (text, 1),
+    };
+    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
+        return Err(error());
+    }
+    number
+        .parse::<u64>()
+        .ok()
+        .and_then(|n| n.checked_mul(multiplier))
+        .ok_or_else(error)
+}
+
 /// Shows `path` relative to `cwd` when it lies inside it, else with the home
 /// directory shortened to `~`, else as is.
 pub fn display_path(path: &Path, cwd: Option<&Path>, home: Option<&Path>) -> String {
@@ -176,6 +204,52 @@ mod tests {
         );
     }
 
+    #[test]
+    fn parse_size_table() {
+        const KIB: u64 = 1024;
+        let ok = [
+            ("0", 0),
+            ("4096", 4096),
+            ("500K", 500 * KIB),
+            ("1M", KIB * KIB),
+            ("2G", 2 * KIB * KIB * KIB),
+            ("0M", 0),
+        ];
+        for (text, bytes) in ok {
+            assert_eq!(parse_size(text), Ok(bytes), "text = {text:?}");
+        }
+        let bad = [
+            "",
+            "K",
+            "1k",
+            "1m",
+            "1MB",
+            "1.5G",
+            "-1M",
+            " 1M",
+            "1 M",
+            "1T",
+            "99999999999999999999",
+            "99999999999999999G",
+        ];
+        for text in bad {
+            assert_eq!(
+                parse_size(text),
+                Err(ParseSizeError(text.to_string())),
+                "text = {text:?}"
+            );
+        }
+    }
+
+    #[test]
+    fn parse_size_error_message() {
+        assert_eq!(
+            parse_size("1k").unwrap_err().to_string(),
+            "invalid size \"1k\": expected a whole number of bytes, or a whole number \
+             followed by K, M or G, for example 500K, 1M or 2G"
+        );
+    }
+
     #[test]
     fn display_path_table() {
         let cwd = Some(Path::new("/home/u/src"));
```

## Appendix B. Step 2: the shared `ui` module

Run the `git mv` of step 2 first.

### B.1 New files

**`crates/hx/src/ui/mod.rs`**, complete file:

<!-- hx:file step=2 path=crates/hx/src/ui/mod.rs -->
```rust
//! Terminal pieces shared by commands: the mode table, prompts, spinners and
//! small text helpers.

pub mod mode;
pub mod progress;
pub mod prompt;
pub mod text;
```

**`crates/hx/src/ui/mode.rs`**, complete file:

<!-- hx:file step=2 path=crates/hx/src/ui/mode.rs -->
```rust
//! What a destructive command does after its listing.

use std::io::{self, IsTerminal};

/// What happens after the listing.
#[derive(Debug, PartialEq, Eq)]
pub enum Mode {
    DryRun,
    DeleteAll,
    Interactive,
}

/// The mode table every destructive command follows. `Err` is a usage error
/// message.
pub fn resolve_mode(
    dry_run: bool,
    yes: bool,
    json: bool,
    all_terminals: bool,
) -> Result<Mode, &'static str> {
    if dry_run {
        Ok(Mode::DryRun)
    } else if yes {
        Ok(Mode::DeleteAll)
    } else if json {
        Err("--json requires --dry-run or --yes")
    } else if all_terminals {
        Ok(Mode::Interactive)
    } else {
        Err("not running in a terminal: pass --dry-run to list or --yes to delete without asking")
    }
}

/// hx prompts only when stdin, stdout and stderr are all terminals.
pub fn all_terminals() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal() && io::stderr().is_terminal()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dry_run_mode() {
        for terminal in [false, true] {
            for json in [false, true] {
                assert_eq!(resolve_mode(true, false, json, terminal), Ok(Mode::DryRun));
            }
        }
    }

    #[test]
    fn yes_mode() {
        for terminal in [false, true] {
            for json in [false, true] {
                assert_eq!(
                    resolve_mode(false, true, json, terminal),
                    Ok(Mode::DeleteAll)
                );
            }
        }
    }

    #[test]
    fn terminal_without_flags_is_interactive() {
        assert_eq!(
            resolve_mode(false, false, false, true),
            Ok(Mode::Interactive)
        );
    }

    #[test]
    fn no_terminal_without_flags_is_usage_error() {
        let message = resolve_mode(false, false, false, false).unwrap_err();
        assert!(
            message.starts_with("not running in a terminal"),
            "{message}"
        );
    }

    #[test]
    fn json_without_mode_flag_is_usage_error() {
        for terminal in [false, true] {
            assert_eq!(
                resolve_mode(false, false, true, terminal),
                Err("--json requires --dry-run or --yes")
            );
        }
    }
}
```

**`crates/hx/src/ui/progress.rs`**, complete file:

<!-- hx:file step=2 path=crates/hx/src/ui/progress.rs -->
```rust
//! Progress shown on stderr while a command works.

use std::time::Duration;

/// A spinner on stderr, or a hidden one when `enabled` is false.
pub fn spinner(enabled: bool, message: String) -> indicatif::ProgressBar {
    if !enabled {
        return indicatif::ProgressBar::hidden();
    }
    let bar = indicatif::ProgressBar::new_spinner();
    bar.enable_steady_tick(Duration::from_millis(100));
    bar.set_message(message);
    bar
}
```

**`crates/hx/src/ui/text.rs`**, complete file:

<!-- hx:file step=2 path=crates/hx/src/ui/text.rs -->
```rust
//! Small pieces of text that every command's output shares.

use std::path::Path;
use std::time::{Duration, SystemTime};

use hx_core::human::{display_path, format_age};

/// What row text depends on besides the row's own values.
pub struct RenderContext<'a> {
    pub now: SystemTime,
    pub cwd: Option<&'a Path>,
    pub home: Option<&'a Path>,
}

impl RenderContext<'_> {
    pub fn path(&self, path: &Path) -> String {
        display_path(path, self.cwd, self.home)
    }

    /// `3 days ago`, or `unknown` without a time. A time in the future
    /// counts as age zero.
    pub fn age(&self, last_modified: Option<SystemTime>) -> String {
        match last_modified {
            None => "unknown".to_string(),
            Some(time) => format_age(self.now.duration_since(time).unwrap_or(Duration::ZERO)),
        }
    }
}

/// `plural(1, "directory", "directories")` is `1 directory`.
pub fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plural_picks_the_form() {
        assert_eq!(plural(0, "item", "items"), "0 items");
        assert_eq!(plural(1, "item", "items"), "1 item");
        assert_eq!(plural(2, "item", "items"), "2 items");
    }

    #[test]
    fn age_text() {
        let now = SystemTime::now();
        let ctx = RenderContext {
            now,
            cwd: None,
            home: None,
        };
        let day = Duration::from_secs(86_400);
        assert_eq!(ctx.age(None), "unknown");
        assert_eq!(ctx.age(Some(now - 3 * day)), "3 days ago");
        assert_eq!(ctx.age(Some(now + day)), "today");
    }
}
```

### B.2 `ui/prompt.rs`, moved from `commands/clean/prompt.rs`

After the `git mv`, this listing replaces the content of the moved file.

**`crates/hx/src/ui/prompt.rs`**, complete file:

<!-- hx:file step=2 path=crates/hx/src/ui/prompt.rs -->
```rust
//! Asking which listed rows to delete.
//!
//! The flow is the same for every destructive command: delete everything,
//! edit the selection in a checklist, or cancel. Only the nouns differ, and
//! they come from a [`Wording`].

use std::io::{self, BufRead, Write};

use hx_core::human::format_size;

use super::text::plural;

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
    /// Indices into the listed rows, ascending.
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

/// Asks about the listed rows. `sizes[i]` is the size of `rows[i]`.
pub fn select(
    prompter: &mut dyn Prompter,
    sizes: &[u64],
    rows: &[String],
) -> anyhow::Result<Selection> {
    let total: u64 = sizes.iter().sum();
    match prompter.confirm_all(sizes.len(), total)? {
        AllChoice::Yes => return Ok(Selection::Delete((0..sizes.len()).collect())),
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
    let bytes: u64 = indices.iter().map(|&i| sizes[i]).sum();
    if prompter.confirm_selected(indices.len(), bytes)? {
        Ok(Selection::Delete(indices))
    } else {
        Ok(Selection::Cancelled)
    }
}

/// The nouns of one command's questions.
#[derive(Debug, Clone, Copy)]
pub struct Wording {
    /// One listed row: `directory`.
    pub one: &'static str,
    /// Several listed rows: `directories`.
    pub many: &'static str,
    /// Title of the checklist.
    pub pick: &'static str,
}

impl Wording {
    pub fn all_question(&self, count: usize, bytes: u64) -> String {
        format!(
            "Delete all {} ({})? [y]es / [e]dit selection / [N]o: ",
            plural(count, self.one, self.many),
            format_size(bytes),
        )
    }

    pub fn selected_question(&self, count: usize, bytes: u64) -> String {
        format!(
            "Delete {} ({})? [y/N]: ",
            plural(count, self.one, self.many),
            format_size(bytes),
        )
    }
}

pub struct TerminalPrompter {
    pub wording: Wording,
}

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
        let question = self.wording.all_question(count, bytes);
        Ok(parse_all_choice(&Self::ask(&question)?))
    }

    fn pick(&mut self, rows: &[String]) -> anyhow::Result<Picked> {
        let picked = inquire::MultiSelect::new(self.wording.pick, rows.to_vec())
            .with_all_selected_by_default()
            .with_page_size(15)
            .raw_prompt();
        match picked {
            Ok(items) => Ok(Picked::Indices(
                items.into_iter().map(|item| item.index).collect(),
            )),
            Err(inquire::InquireError::OperationCanceled) => Ok(Picked::Cancelled),
            Err(inquire::InquireError::OperationInterrupted) => Ok(Picked::Interrupted),
            Err(err) => Err(err.into()),
        }
    }

    fn confirm_selected(&mut self, count: usize, bytes: u64) -> anyhow::Result<bool> {
        let question = self.wording.selected_question(count, bytes);
        Ok(parse_yes(&Self::ask(&question)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns pre-set answers and records what it was asked.
    #[derive(Default)]
    struct Scripted {
        all: Option<AllChoice>,
        picked: Option<Picked>,
        confirm: Option<bool>,
        asked_all: Option<(usize, u64)>,
        asked_selected: Option<(usize, u64)>,
        picked_rows: Option<Vec<String>>,
    }

    impl Prompter for Scripted {
        fn confirm_all(&mut self, count: usize, bytes: u64) -> anyhow::Result<AllChoice> {
            self.asked_all = Some((count, bytes));
            Ok(self.all.take().expect("confirm_all not scripted"))
        }

        fn pick(&mut self, rows: &[String]) -> anyhow::Result<Picked> {
            self.picked_rows = Some(rows.to_vec());
            Ok(self.picked.take().expect("pick not scripted"))
        }

        fn confirm_selected(&mut self, count: usize, bytes: u64) -> anyhow::Result<bool> {
            self.asked_selected = Some((count, bytes));
            Ok(self.confirm.take().expect("confirm_selected not scripted"))
        }
    }

    fn run(prompter: &mut Scripted) -> Selection {
        let sizes = [100, 20, 4];
        let rows: Vec<String> = (0..sizes.len()).map(|i| format!("row {i}")).collect();
        select(prompter, &sizes, &rows).unwrap()
    }

    #[test]
    fn parse_all_choice_answers() {
        for (line, expected) in [
            ("y\n", AllChoice::Yes),
            ("Y", AllChoice::Yes),
            (" yes \n", AllChoice::Yes),
            ("e", AllChoice::Edit),
            ("EDIT\n", AllChoice::Edit),
            ("", AllChoice::No),
            ("\n", AllChoice::No),
            ("n", AllChoice::No),
            ("maybe", AllChoice::No),
        ] {
            assert_eq!(parse_all_choice(line), expected, "line = {line:?}");
        }
    }

    #[test]
    fn parse_yes_answers() {
        for (line, expected) in [
            ("y\n", true),
            ("Y", true),
            (" yes \n", true),
            ("e", false),
            ("EDIT", false),
            ("", false),
            ("n", false),
            ("maybe", false),
        ] {
            assert_eq!(parse_yes(line), expected, "line = {line:?}");
        }
    }

    #[test]
    fn yes_selects_everything() {
        let mut prompter = Scripted {
            all: Some(AllChoice::Yes),
            ..Default::default()
        };
        assert_eq!(run(&mut prompter), Selection::Delete(vec![0, 1, 2]));
        assert_eq!(prompter.asked_all, Some((3, 124)));
        assert!(prompter.picked_rows.is_none());
    }

    #[test]
    fn no_cancels() {
        let mut prompter = Scripted {
            all: Some(AllChoice::No),
            ..Default::default()
        };
        assert_eq!(run(&mut prompter), Selection::Cancelled);
        assert!(prompter.picked_rows.is_none());
    }

    #[test]
    fn edit_then_confirm_selects_picked() {
        let mut prompter = Scripted {
            all: Some(AllChoice::Edit),
            picked: Some(Picked::Indices(vec![2, 0])),
            confirm: Some(true),
            ..Default::default()
        };
        assert_eq!(run(&mut prompter), Selection::Delete(vec![0, 2]));
        assert_eq!(prompter.asked_selected, Some((2, 104)));
        assert_eq!(
            prompter.picked_rows,
            Some(vec!["row 0".into(), "row 1".into(), "row 2".into()])
        );
    }

    #[test]
    fn edit_then_decline_cancels() {
        let mut prompter = Scripted {
            all: Some(AllChoice::Edit),
            picked: Some(Picked::Indices(vec![1])),
            confirm: Some(false),
            ..Default::default()
        };
        assert_eq!(run(&mut prompter), Selection::Cancelled);
        assert_eq!(prompter.asked_selected, Some((1, 20)));
    }

    #[test]
    fn edit_with_nothing_picked_cancels() {
        let mut prompter = Scripted {
            all: Some(AllChoice::Edit),
            picked: Some(Picked::Indices(vec![])),
            ..Default::default()
        };
        assert_eq!(run(&mut prompter), Selection::Cancelled);
        assert!(prompter.asked_selected.is_none());
    }

    #[test]
    fn edit_cancelled_with_esc_cancels() {
        let mut prompter = Scripted {
            all: Some(AllChoice::Edit),
            picked: Some(Picked::Cancelled),
            ..Default::default()
        };
        assert_eq!(run(&mut prompter), Selection::Cancelled);
        assert!(prompter.asked_selected.is_none());
    }

    #[test]
    fn edit_interrupted_is_interrupted() {
        let mut prompter = Scripted {
            all: Some(AllChoice::Edit),
            picked: Some(Picked::Interrupted),
            ..Default::default()
        };
        assert_eq!(run(&mut prompter), Selection::Interrupted);
        assert!(prompter.asked_selected.is_none());
    }

    #[test]
    fn wording_builds_both_questions() {
        let directories = Wording {
            one: "directory",
            many: "directories",
            pick: "Select directories to delete",
        };
        assert_eq!(
            directories.all_question(3, 2048),
            "Delete all 3 directories (2.0 KiB)? [y]es / [e]dit selection / [N]o: "
        );
        assert_eq!(
            directories.selected_question(1, 512),
            "Delete 1 directory (512 B)? [y/N]: "
        );
        let items = Wording {
            one: "item",
            many: "items",
            pick: "Select items to delete",
        };
        assert_eq!(
            items.all_question(1, 0),
            "Delete all 1 item (0 B)? [y]es / [e]dit selection / [N]o: "
        );
        assert_eq!(
            items.selected_question(2, 1024),
            "Delete 2 items (1.0 KiB)? [y/N]: "
        );
    }
}
```

### B.3 `hx clean` uses the shared module

Patch for `crates/hx/src/main.rs`, `crates/hx/src/commands/clean/mod.rs`, `crates/hx/src/commands/clean/render.rs`:

<!-- hx:patch step=2 -->
```diff
diff --git a/crates/hx/src/commands/clean/mod.rs b/crates/hx/src/commands/clean/mod.rs
index 8e38418..f641370 100644
--- a/crates/hx/src/commands/clean/mod.rs
+++ b/crates/hx/src/commands/clean/mod.rs
@@ -1,6 +1,5 @@
 //! `hx clean`: the pipeline of plan section 4.2.
 
-mod prompt;
 mod render;
 mod report;
 
@@ -8,7 +7,7 @@ use std::fs;
 use std::io::{self, IsTerminal, Write};
 use std::path::PathBuf;
 use std::process::ExitCode;
-use std::time::{Duration, SystemTime};
+use std::time::SystemTime;
 
 use hx_clean::{
     Artifact, GitCheck, RuleSet, ScanOptions, ScanWarning, SkipReason, Skipped, check_git,
@@ -17,42 +16,18 @@ use hx_clean::{
 
 use crate::cli::{CleanArgs, usage_error};
 use crate::config::Config;
-use prompt::{Selection, TerminalPrompter};
-use render::{RenderContext, plural};
+use crate::ui::mode::{Mode, all_terminals, resolve_mode};
+use crate::ui::progress::spinner;
+use crate::ui::prompt::{self, Selection, TerminalPrompter, Wording};
+use crate::ui::text::{RenderContext, plural};
 use report::{Outcome, Report, ReportInput};
 
-/// What happens after the listing.
-#[derive(Debug, PartialEq, Eq)]
-enum Mode {
-    DryRun,
-    DeleteAll,
-    Interactive,
-}
-
-/// The mode table of plan 4.2. `Err` is a usage error message.
-fn resolve_mode(
-    dry_run: bool,
-    yes: bool,
-    json: bool,
-    all_terminals: bool,
-) -> Result<Mode, &'static str> {
-    if dry_run {
-        Ok(Mode::DryRun)
-    } else if yes {
-        Ok(Mode::DeleteAll)
-    } else if json {
-        Err("--json requires --dry-run or --yes")
-    } else if all_terminals {
-        Ok(Mode::Interactive)
-    } else {
-        Err("not running in a terminal: pass --dry-run to list or --yes to delete without asking")
-    }
-}
-
-/// hx prompts only when stdin, stdout and stderr are all terminals.
-fn all_terminals() -> bool {
-    io::stdin().is_terminal() && io::stdout().is_terminal() && io::stderr().is_terminal()
-}
+/// The nouns of the questions `hx clean` asks.
+const WORDING: Wording = Wording {
+    one: "directory",
+    many: "directories",
+    pick: "Select directories to delete",
+};
 
 pub fn run(args: &CleanArgs, config: &Config) -> anyhow::Result<ExitCode> {
     let mode = resolve_mode(args.dry_run, args.yes, args.json, all_terminals())
@@ -129,7 +104,9 @@ pub fn run(args: &CleanArgs, config: &Config) -> anyhow::Result<ExitCode> {
         Mode::DeleteAll => (0..artifacts.len()).collect(),
         Mode::Interactive => {
             io::stdout().flush()?;
-            match prompt::select(&mut TerminalPrompter, &artifacts, &table.rows)? {
+            let sizes: Vec<u64> = artifacts.iter().map(|a| a.size_bytes).collect();
+            let mut prompter = TerminalPrompter { wording: WORDING };
+            match prompt::select(&mut prompter, &sizes, &table.rows)? {
                 Selection::Delete(indices) => indices,
                 Selection::Cancelled => {
                     println!("Nothing deleted.");
@@ -194,17 +171,6 @@ pub fn run(args: &CleanArgs, config: &Config) -> anyhow::Result<ExitCode> {
     })
 }
 
-/// A spinner on stderr, or a hidden one when `enabled` is false.
-fn spinner(enabled: bool, message: String) -> indicatif::ProgressBar {
-    if !enabled {
-        return indicatif::ProgressBar::hidden();
-    }
-    let bar = indicatif::ProgressBar::new_spinner();
-    bar.enable_steady_tick(Duration::from_millis(100));
-    bar.set_message(message);
-    bar
-}
-
 /// Largest first; ties by path.
 fn sort(artifacts: &mut [Artifact]) {
     artifacts.sort_by(|a, b| {
@@ -263,54 +229,6 @@ fn print_notes(
 mod tests {
     use super::*;
 
-    #[test]
-    fn dry_run_mode() {
-        for terminal in [false, true] {
-            for json in [false, true] {
-                assert_eq!(resolve_mode(true, false, json, terminal), Ok(Mode::DryRun));
-            }
-        }
-    }
-
-    #[test]
-    fn yes_mode() {
-        for terminal in [false, true] {
-            for json in [false, true] {
-                assert_eq!(
-                    resolve_mode(false, true, json, terminal),
-                    Ok(Mode::DeleteAll)
-                );
-            }
-        }
-    }
-
-    #[test]
-    fn terminal_without_flags_is_interactive() {
-        assert_eq!(
-            resolve_mode(false, false, false, true),
-            Ok(Mode::Interactive)
-        );
-    }
-
-    #[test]
-    fn no_terminal_without_flags_is_usage_error() {
-        let message = resolve_mode(false, false, false, false).unwrap_err();
-        assert!(
-            message.starts_with("not running in a terminal"),
-            "{message}"
-        );
-    }
-
-    #[test]
-    fn json_without_mode_flag_is_usage_error() {
-        for terminal in [false, true] {
-            assert_eq!(
-                resolve_mode(false, false, true, terminal),
-                Err("--json requires --dry-run or --yes")
-            );
-        }
-    }
-
     #[test]
     fn sort_is_largest_first_then_path() {
         let artifact = |path: &str, size| Artifact {
diff --git a/crates/hx/src/commands/clean/render.rs b/crates/hx/src/commands/clean/render.rs
index 706dee6..b32df96 100644
--- a/crates/hx/src/commands/clean/render.rs
+++ b/crates/hx/src/commands/clean/render.rs
@@ -2,23 +2,11 @@
 
 use std::collections::HashSet;
 use std::path::Path;
-use std::time::{Duration, SystemTime};
 
 use hx_clean::Artifact;
-use hx_core::human::{display_path, format_age, format_size};
+use hx_core::human::format_size;
 
-/// What row text depends on besides the artifact itself.
-pub struct RenderContext<'a> {
-    pub now: SystemTime,
-    pub cwd: Option<&'a Path>,
-    pub home: Option<&'a Path>,
-}
-
-impl RenderContext<'_> {
-    pub fn path(&self, path: &Path) -> String {
-        display_path(path, self.cwd, self.home)
-    }
-}
+use crate::ui::text::{RenderContext, plural};
 
 pub struct Table {
     pub header: String,
@@ -33,7 +21,7 @@ pub fn table(artifacts: &[Artifact], ctx: &RenderContext) -> Table {
             [
                 format_size(a.size_bytes),
                 a.dir_name.clone(),
-                modified(a.last_modified, ctx.now),
+                ctx.age(a.last_modified),
                 ctx.path(&a.project),
             ]
         })
@@ -60,18 +48,6 @@ pub fn table(artifacts: &[Artifact], ctx: &RenderContext) -> Table {
     }
 }
 
-fn modified(last_modified: Option<SystemTime>, now: SystemTime) -> String {
-    match last_modified {
-        None => "unknown".to_string(),
-        Some(time) => format_age(now.duration_since(time).unwrap_or(Duration::ZERO)),
-    }
-}
-
-/// `plural(1, "directory", "directories")` is `1 directory`.
-pub fn plural(count: usize, one: &str, many: &str) -> String {
-    format!("{count} {}", if count == 1 { one } else { many })
-}
-
 pub fn total_size(artifacts: &[Artifact]) -> u64 {
     artifacts.iter().map(|a| a.size_bytes).sum()
 }
@@ -100,6 +76,7 @@ pub fn deleted_line(deleted: usize, bytes: u64, failed: usize) -> String {
 mod tests {
     use super::*;
     use std::path::PathBuf;
+    use std::time::{Duration, SystemTime};
 
     const DAY: Duration = Duration::from_secs(86_400);
 
diff --git a/crates/hx/src/main.rs b/crates/hx/src/main.rs
index f776754..0d011a8 100644
--- a/crates/hx/src/main.rs
+++ b/crates/hx/src/main.rs
@@ -2,6 +2,7 @@ mod cli;
 mod commands;
 mod config;
 mod meta;
+mod ui;
 
 use std::process::ExitCode;
 
```

## Appendix C. Step 3: the crate, kinds, identifiers, locations

**`crates/hx-mac-clean/Cargo.toml`**, complete file:

<!-- hx:file step=3 path=crates/hx-mac-clean/Cargo.toml -->
```toml
[package]
name = "hx-mac-clean"
description = "Domain logic of hx mac-clean: find leftovers and stale files in a macOS home directory"
version.workspace = true
edition.workspace = true
publish.workspace = true

[lints]
workspace = true

[dependencies]
```

**`crates/hx-mac-clean/src/lib.rs`**, complete file:

<!-- hx:file step=3 path=crates/hx-mac-clean/src/lib.rs -->
```rust
//! Domain logic of `hx mac-clean`. No terminal I/O lives here (ADR-0001).

pub mod bundle_id;
pub mod locations;
pub mod model;

pub use bundle_id::{BundleId, vendor_of};
pub use locations::{
    LEFTOVER_LOCATIONS, LeftoverLocation, PROTECTED_PREFIXES, STALE_LOCATIONS, StaleLocation,
    is_protected,
};
pub use model::{Item, Kind, ScanWarning};
```

**`crates/hx-mac-clean/src/model.rs`**, complete file:

<!-- hx:file step=3 path=crates/hx-mac-clean/src/model.rs -->
```rust
//! Values passed between the stages of `hx mac-clean`.

use std::path::PathBuf;
use std::time::SystemTime;

/// Why an item is offered (ADR-0006).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// Data of an app that is no longer installed.
    Leftover,
    /// An entry of `~/Library/Caches`.
    Cache,
    /// An entry of `~/Library/Logs`.
    Log,
    /// Build output and device support files kept by Xcode.
    Xcode,
    /// A disk image or installer package in `~/Downloads`.
    Installer,
}

impl Kind {
    pub const ALL: [Kind; 5] = [
        Kind::Leftover,
        Kind::Cache,
        Kind::Log,
        Kind::Xcode,
        Kind::Installer,
    ];

    /// The name used on the command line, in the config file and in reports.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Leftover => "leftover",
            Kind::Cache => "cache",
            Kind::Log => "log",
            Kind::Xcode => "xcode",
            Kind::Installer => "installer",
        }
    }

    pub fn from_name(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// `leftover, cache, log, xcode, installer`
    pub fn names() -> String {
        Kind::ALL.map(Kind::name).join(", ")
    }
}

/// A file or directory offered for removal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Absolute path.
    pub path: PathBuf,
    pub kind: Kind,
    /// For a leftover: the bundle identifier in its name, as written.
    pub bundle_id: Option<String>,
    /// Newest modification time in the item's tree. For a leftover: in the
    /// trees of everything that belongs to the same vendor.
    pub last_modified: Option<SystemTime>,
    /// Disk usage in bytes.
    pub size_bytes: u64,
}

/// Something that could not be read during the scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanWarning {
    pub path: PathBuf,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_names_round_trip() {
        for kind in Kind::ALL {
            assert_eq!(Kind::from_name(kind.name()), Some(kind));
        }
        assert_eq!(Kind::from_name("caches"), None);
        assert_eq!(Kind::from_name("Cache"), None);
        assert_eq!(Kind::names(), "leftover, cache, log, xcode, installer");
    }
}
```

**`crates/hx-mac-clean/src/bundle_id.rs`**, complete file:

<!-- hx:file step=3 path=crates/hx-mac-clean/src/bundle_id.rs -->
```rust
//! Reverse-DNS identifiers such as `com.example.Editor` (ADR-0006).

/// An identifier read from the name of a file or directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleId {
    text: String,
    key: String,
    vendor_len: usize,
}

impl BundleId {
    /// Accepts three or more labels separated by dots. A label is one or
    /// more ASCII letters, digits, `-` or `_`; the first label is at least
    /// two letters and nothing else.
    pub fn parse(text: &str) -> Option<Self> {
        let labels: Vec<&str> = text.split('.').collect();
        if labels.len() < 3 {
            return None;
        }
        let valid = |label: &&str| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        };
        if !labels.iter().all(valid) {
            return None;
        }
        let first = labels[0];
        if first.len() < 2 || !first.bytes().all(|b| b.is_ascii_alphabetic()) {
            return None;
        }
        Some(Self {
            text: text.to_string(),
            key: text.to_ascii_lowercase(),
            vendor_len: first.len() + 1 + labels[1].len(),
        })
    }

    /// The identifier as written.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The identifier in lower case, for comparing.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The first two labels in lower case: `com.example`.
    pub fn vendor(&self) -> &str {
        &self.key[..self.vendor_len]
    }
}

/// The vendor of any identifier, in lower case: its first two labels, or the
/// whole identifier when it has fewer than three.
pub fn vendor_of(id: &str) -> String {
    let lower = id.to_ascii_lowercase();
    match lower.match_indices('.').nth(1) {
        Some((second_dot, _)) => lower[..second_dot].to_string(),
        None => lower,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_reverse_dns_names() {
        for text in [
            "com.example.Editor",
            "org.videolan.vlc",
            "com.1password.1password",
            "com.example.app.helper",
            "io.github.some-user.some_app",
            "us.zoom.xos",
        ] {
            let id = BundleId::parse(text).unwrap_or_else(|| panic!("rejected {text}"));
            assert_eq!(id.as_str(), text);
        }
    }

    #[test]
    fn rejects_everything_else() {
        for text in [
            "",
            "Homebrew",
            "pip",
            "Cache.db",
            "io.mpv",
            "com.example.",
            ".com.example.app",
            "com..app",
            "com.example.My App",
            "com.example.app@2",
            "1.2.3",
            "2BUA8C4S2C.com.example.app",
            "a.example.app",
            "c0m.example.app",
        ] {
            assert!(BundleId::parse(text).is_none(), "accepted {text:?}");
        }
    }

    #[test]
    fn key_and_vendor_are_lower_case() {
        let id = BundleId::parse("com.Example.Editor.Helper").unwrap();
        assert_eq!(id.as_str(), "com.Example.Editor.Helper");
        assert_eq!(id.key(), "com.example.editor.helper");
        assert_eq!(id.vendor(), "com.example");
    }

    #[test]
    fn vendor_of_any_identifier() {
        assert_eq!(vendor_of("com.Example.Editor"), "com.example");
        assert_eq!(vendor_of("com.example.editor.helper"), "com.example");
        assert_eq!(vendor_of("io.mpv"), "io.mpv");
        assert_eq!(vendor_of("Standalone"), "standalone");
        assert_eq!(vendor_of(""), "");
        // A parsed identifier and `vendor_of` agree.
        let id = BundleId::parse("org.Mozilla.firefox").unwrap();
        assert_eq!(id.vendor(), vendor_of(id.as_str()));
    }
}
```

**`crates/hx-mac-clean/src/locations.rs`**, complete file:

<!-- hx:file step=3 path=crates/hx-mac-clean/src/locations.rs -->
```rust
//! Where `hx mac-clean` looks, relative to the home directory (ADR-0006).

use crate::bundle_id::BundleId;
use crate::model::Kind;

/// A directory whose entries are named after the bundle identifier of the
/// app that owns them.
#[derive(Debug)]
pub struct LeftoverLocation {
    pub dir: &'static str,
    /// What follows the identifier in an entry name. The empty suffix means
    /// the whole name is the identifier.
    pub suffixes: &'static [&'static str],
    /// True when only an app with windows or a sandbox writes here, so an
    /// entry proves that the identifier belonged to an app.
    pub evidence: bool,
}

impl LeftoverLocation {
    /// The identifier in `name`, if `name` has the shape this location uses.
    pub fn identifier(&self, name: &str) -> Option<BundleId> {
        self.suffixes
            .iter()
            .find_map(|suffix| name.strip_suffix(suffix).and_then(BundleId::parse))
    }
}

pub const LEFTOVER_LOCATIONS: &[LeftoverLocation] = &[
    LeftoverLocation {
        dir: "Library/Preferences",
        suffixes: &[".plist"],
        evidence: true,
    },
    LeftoverLocation {
        dir: "Library/Saved Application State",
        suffixes: &[".savedState"],
        evidence: true,
    },
    LeftoverLocation {
        dir: "Library/Containers",
        suffixes: &[""],
        evidence: true,
    },
    LeftoverLocation {
        dir: "Library/Application Scripts",
        suffixes: &[""],
        evidence: true,
    },
    LeftoverLocation {
        dir: "Library/Application Support",
        suffixes: &[""],
        evidence: false,
    },
    LeftoverLocation {
        dir: "Library/Caches",
        suffixes: &[""],
        evidence: false,
    },
    LeftoverLocation {
        dir: "Library/Logs",
        suffixes: &[""],
        evidence: false,
    },
    LeftoverLocation {
        dir: "Library/HTTPStorages",
        suffixes: &[".binarycookies", ""],
        evidence: false,
    },
    LeftoverLocation {
        dir: "Library/WebKit",
        suffixes: &[""],
        evidence: false,
    },
];

/// A directory whose entries are disposable once nothing has touched them
/// for a while.
#[derive(Debug)]
pub struct StaleLocation {
    pub kind: Kind,
    pub dir: &'static str,
    /// Empty: every entry, file or directory. Otherwise: only regular files
    /// with one of these extensions, compared without regard to case.
    pub extensions: &'static [&'static str],
}

impl StaleLocation {
    pub fn accepts(&self, name: &str, is_dir: bool) -> bool {
        if self.extensions.is_empty() {
            return true;
        }
        if is_dir {
            return false;
        }
        match name.rsplit_once('.') {
            Some((stem, extension)) => {
                !stem.is_empty()
                    && self
                        .extensions
                        .iter()
                        .any(|e| e.eq_ignore_ascii_case(extension))
            }
            None => false,
        }
    }
}

pub const STALE_LOCATIONS: &[StaleLocation] = &[
    StaleLocation {
        kind: Kind::Cache,
        dir: "Library/Caches",
        extensions: &[],
    },
    StaleLocation {
        kind: Kind::Log,
        dir: "Library/Logs",
        extensions: &[],
    },
    StaleLocation {
        kind: Kind::Xcode,
        dir: "Library/Developer/Xcode/DerivedData",
        extensions: &[],
    },
    StaleLocation {
        kind: Kind::Xcode,
        dir: "Library/Developer/Xcode/iOS DeviceSupport",
        extensions: &[],
    },
    StaleLocation {
        kind: Kind::Xcode,
        dir: "Library/Developer/Xcode/watchOS DeviceSupport",
        extensions: &[],
    },
    StaleLocation {
        kind: Kind::Xcode,
        dir: "Library/Developer/Xcode/tvOS DeviceSupport",
        extensions: &[],
    },
    StaleLocation {
        kind: Kind::Xcode,
        dir: "Library/Developer/CoreSimulator/Caches",
        extensions: &[],
    },
    StaleLocation {
        kind: Kind::Installer,
        dir: "Downloads",
        extensions: &["dmg", "pkg"],
    },
];

/// Entries whose name starts with one of these, in any letter case, are
/// never offered. They belong to macOS itself or to runtimes that have no
/// app bundle in the app directories.
pub const PROTECTED_PREFIXES: &[&str] = &[
    "com.apple.",
    "org.cups.",
    "org.python.",
    "net.java.",
    "com.oracle.",
];

pub fn is_protected(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    PROTECTED_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leftover(dir: &str) -> &'static LeftoverLocation {
        LEFTOVER_LOCATIONS
            .iter()
            .find(|l| l.dir == dir)
            .unwrap_or_else(|| panic!("no location {dir}"))
    }

    fn id_in(dir: &str, name: &str) -> Option<String> {
        leftover(dir)
            .identifier(name)
            .map(|id| id.as_str().to_string())
    }

    #[test]
    fn identifier_strips_the_location_suffix() {
        let prefs = "Library/Preferences";
        assert_eq!(
            id_in(prefs, "com.example.Editor.plist").as_deref(),
            Some("com.example.Editor")
        );
        assert_eq!(id_in(prefs, "com.example.Editor"), None);
        assert_eq!(id_in(prefs, "loginwindow.plist"), None);

        let state = "Library/Saved Application State";
        assert_eq!(
            id_in(state, "com.example.Editor.savedState").as_deref(),
            Some("com.example.Editor")
        );
        assert_eq!(id_in(state, "com.example.Editor"), None);

        let caches = "Library/Caches";
        assert_eq!(
            id_in(caches, "com.example.Editor").as_deref(),
            Some("com.example.Editor")
        );
        assert_eq!(id_in(caches, "Homebrew"), None);

        // Both a directory and a cookie file are named after the app here.
        let http = "Library/HTTPStorages";
        assert_eq!(
            id_in(http, "com.example.Editor").as_deref(),
            Some("com.example.Editor")
        );
        assert_eq!(
            id_in(http, "com.example.Editor.binarycookies").as_deref(),
            Some("com.example.Editor")
        );
    }

    #[test]
    fn tables_are_well_formed() {
        for location in LEFTOVER_LOCATIONS {
            assert!(!location.suffixes.is_empty(), "{}", location.dir);
            assert!(!location.dir.starts_with('/'), "{}", location.dir);
            // A longer suffix must come before the empty one, or the empty
            // one would always win.
            if let Some(index) = location.suffixes.iter().position(|s| s.is_empty()) {
                assert_eq!(index, location.suffixes.len() - 1, "{}", location.dir);
            }
        }
        for location in STALE_LOCATIONS {
            assert!(!location.dir.starts_with('/'), "{}", location.dir);
            assert_ne!(location.kind, Kind::Leftover, "{}", location.dir);
        }
        for kind in Kind::ALL {
            let used = kind == Kind::Leftover || STALE_LOCATIONS.iter().any(|l| l.kind == kind);
            assert!(used, "no location for {}", kind.name());
        }
        assert!(LEFTOVER_LOCATIONS.iter().any(|l| l.evidence));
        for prefix in PROTECTED_PREFIXES {
            assert!(prefix.ends_with('.'), "{prefix}");
            assert_eq!(*prefix, prefix.to_ascii_lowercase(), "{prefix}");
        }
    }

    #[test]
    fn stale_location_filters_by_extension() {
        let any = &STALE_LOCATIONS[0];
        assert!(any.accepts("whatever", true));
        assert!(any.accepts("file.bin", false));

        let downloads = STALE_LOCATIONS
            .iter()
            .find(|l| l.kind == Kind::Installer)
            .unwrap();
        assert!(downloads.accepts("Editor-1.2.dmg", false));
        assert!(downloads.accepts("Setup.PKG", false));
        assert!(!downloads.accepts("notes.txt", false));
        assert!(!downloads.accepts("dmg", false));
        assert!(!downloads.accepts(".dmg", false));
        // A directory is never an installer, whatever it is called.
        assert!(!downloads.accepts("Old.pkg", true));
    }

    #[test]
    fn protected_names() {
        assert!(is_protected("com.apple.Safari"));
        assert!(is_protected("com.apple.finder.plist"));
        assert!(is_protected("COM.APPLE.dt.Xcode"));
        assert!(is_protected("org.cups.PrintingPrefs.plist"));
        assert!(!is_protected("com.applesauce.app"));
        assert!(!is_protected("com.example.Editor"));
        assert!(!is_protected("Homebrew"));
    }
}
```

## Appendix D. Step 4: installed apps

**`crates/hx-mac-clean/src/apps.rs`**, complete file:

<!-- hx:file step=4 path=crates/hx-mac-clean/src/apps.rs -->
```rust
//! Which apps are installed, by bundle identifier (ADR-0006).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::bundle_id::vendor_of;

/// An app is found at most this many levels below an app directory:
/// `/Applications/Utilities/Vendor/Suite/Tool.app` is at level four.
const OUTER_DEPTH: usize = 4;
/// A bundle nested in an app is found at most this many levels below the
/// app: `Editor.app/Contents/Library/LoginItems/Helper.app` is at level four.
const INNER_DEPTH: usize = 4;
/// Nested bundles that have an identifier of their own.
const NESTED_EXTENSIONS: &[&str] = &["app", "appex", "xpc"];

/// The vendors of every bundle identifier that was found.
#[derive(Debug, Clone, Default)]
pub struct InstalledApps {
    vendors: HashSet<String>,
    bundles: usize,
}

impl InstalledApps {
    pub fn from_ids<I, S>(ids: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut apps = Self::default();
        for id in ids {
            apps.add(id.as_ref());
        }
        apps
    }

    fn add(&mut self, id: &str) {
        self.vendors.insert(vendor_of(id));
        self.bundles += 1;
    }

    /// `vendor` must be in lower case, as [`crate::BundleId::vendor`] is.
    pub fn has_vendor(&self, vendor: &str) -> bool {
        self.vendors.contains(vendor)
    }

    /// How many bundles with an identifier were found.
    pub fn bundles(&self) -> usize {
        self.bundles
    }

    pub fn is_empty(&self) -> bool {
        self.bundles == 0
    }
}

/// Reads the identifier of every app under `dirs`, and of the helper apps,
/// extensions and services nested in those apps. Directories that are
/// missing or unreadable are passed over.
pub fn discover_apps(dirs: &[PathBuf]) -> InstalledApps {
    let mut apps = InstalledApps::default();
    for dir in dirs {
        walk_outer(dir, OUTER_DEPTH, &mut apps);
    }
    apps
}

fn walk_outer(dir: &Path, levels: usize, apps: &mut InstalledApps) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        let path = entry.path();
        if has_extension(&path, &["app"]) {
            // `Path::is_dir` follows symlinks on purpose: an app that is a
            // symlink (Safari on recent macOS) is still installed.
            if path.is_dir() {
                record(&path, apps);
                walk_inner(&path, INNER_DEPTH, apps);
            }
        } else if levels > 1 && is_real_dir(&entry) {
            walk_outer(&path, levels - 1, apps);
        }
    }
}

fn walk_inner(dir: &Path, levels: usize, apps: &mut InstalledApps) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        if !is_real_dir(&entry) {
            continue;
        }
        let path = entry.path();
        if has_extension(&path, NESTED_EXTENSIONS) {
            record(&path, apps);
        }
        if levels > 1 {
            walk_inner(&path, levels - 1, apps);
        }
    }
}

/// True for a directory that is not a symlink.
fn is_real_dir(entry: &fs::DirEntry) -> bool {
    entry.file_type().map(|t| t.is_dir()).unwrap_or(false)
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| extensions.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

fn record(bundle: &Path, apps: &mut InstalledApps) {
    if let Some(id) = bundle_identifier(bundle) {
        apps.add(&id);
    }
}

/// `CFBundleIdentifier` from the bundle's `Info.plist`, which is XML or
/// binary. macOS bundles keep the file in `Contents`; bundles in the iOS
/// layout keep it at the top.
fn bundle_identifier(bundle: &Path) -> Option<String> {
    ["Contents/Info.plist", "Info.plist"]
        .iter()
        .find_map(|relative| {
            let value = plist::Value::from_file(bundle.join(relative)).ok()?;
            let id = value
                .as_dictionary()?
                .get("CFBundleIdentifier")?
                .as_string()?;
            (!id.is_empty()).then(|| id.to_string())
        })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Writes an XML `Info.plist` that names `id`.
    pub(crate) fn write_info(path: &Path, id: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
             \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\">\n<dict>\n\
             \t<key>CFBundleName</key>\n\t<string>Test</string>\n\
             \t<key>CFBundleIdentifier</key>\n\t<string>{id}</string>\n\
             </dict>\n</plist>\n"
        );
        fs::write(path, text).unwrap();
    }

    /// Creates `<dir>/<name>` as an app bundle with identifier `id`.
    pub(crate) fn make_app(dir: &Path, name: &str, id: &str) -> PathBuf {
        let app = dir.join(name);
        write_info(&app.join("Contents/Info.plist"), id);
        app
    }

    #[test]
    fn finds_apps_and_their_vendors() {
        let tmp = tempfile::tempdir().unwrap();
        let apps_dir = tmp.path().join("Applications");
        make_app(&apps_dir, "Editor.app", "com.Example.Editor");
        make_app(&apps_dir.join("Utilities"), "Tool.app", "org.tools.tool");
        let apps = discover_apps(&[apps_dir]);
        assert_eq!(apps.bundles(), 2);
        assert!(apps.has_vendor("com.example"));
        assert!(apps.has_vendor("org.tools"));
        assert!(!apps.has_vendor("com.other"));
        assert!(!apps.is_empty());
    }

    #[test]
    fn searches_folders_to_a_limited_depth() {
        let tmp = tempfile::tempdir().unwrap();
        let apps_dir = tmp.path().join("Applications");
        make_app(&apps_dir.join("a/b/c"), "Deep.app", "com.deep.app");
        make_app(&apps_dir.join("a/b/c/d"), "TooDeep.app", "com.toodeep.app");
        let apps = discover_apps(&[apps_dir]);
        assert!(apps.has_vendor("com.deep"));
        assert!(!apps.has_vendor("com.toodeep"));
    }

    #[test]
    fn finds_nested_bundles() {
        let tmp = tempfile::tempdir().unwrap();
        let apps_dir = tmp.path().join("Applications");
        let app = make_app(&apps_dir, "Suite.app", "com.suite.main");
        write_info(
            &app.join("Contents/MacOS/Desktop.app/Contents/Info.plist"),
            "com.electron.desktop",
        );
        write_info(
            &app.join("Contents/PlugIns/Share.appex/Contents/Info.plist"),
            "net.share.extension",
        );
        write_info(
            &app.join("Contents/XPCServices/Worker.xpc/Contents/Info.plist"),
            "dev.worker.service",
        );
        write_info(
            &app.join("Contents/Library/LoginItems/Helper.app/Contents/Info.plist"),
            "io.helper.login",
        );
        // Too deep, and a framework is not a nested bundle we read.
        write_info(
            &app.join("Contents/a/b/c/d/Far.app/Contents/Info.plist"),
            "com.far.app",
        );
        write_info(
            &app.join("Contents/Frameworks/Kit.framework/Resources/Info.plist"),
            "org.kit.framework",
        );
        let apps = discover_apps(&[apps_dir]);
        for vendor in [
            "com.suite",
            "com.electron",
            "net.share",
            "dev.worker",
            "io.helper",
        ] {
            assert!(apps.has_vendor(vendor), "missing {vendor}");
        }
        assert!(!apps.has_vendor("com.far"));
        assert!(!apps.has_vendor("org.kit"));
        assert_eq!(apps.bundles(), 5);
    }

    #[test]
    fn reads_binary_plists_and_the_ios_layout() {
        let tmp = tempfile::tempdir().unwrap();
        let apps_dir = tmp.path().join("Applications");

        let binary = apps_dir.join("Binary.app/Contents");
        fs::create_dir_all(&binary).unwrap();
        let mut dict = plist::Dictionary::new();
        dict.insert(
            "CFBundleIdentifier".to_string(),
            plist::Value::String("com.binary.app".to_string()),
        );
        plist::Value::Dictionary(dict)
            .to_file_binary(binary.join("Info.plist"))
            .unwrap();

        // An iOS app: the outer bundle has no Info.plist of its own.
        write_info(
            &apps_dir.join("Phone.app/Wrapper/Phone.app/Info.plist"),
            "com.phone.app",
        );

        let apps = discover_apps(&[apps_dir]);
        assert!(apps.has_vendor("com.binary"));
        assert!(apps.has_vendor("com.phone"));
        assert_eq!(apps.bundles(), 2);
    }

    #[test]
    fn passes_over_what_it_cannot_use() {
        let tmp = tempfile::tempdir().unwrap();
        let apps_dir = tmp.path().join("Applications");
        // Not a bundle: a plain file with the right extension.
        fs::create_dir_all(&apps_dir).unwrap();
        fs::write(apps_dir.join("File.app"), b"x").unwrap();
        // No Info.plist, a broken one, and one without an identifier.
        fs::create_dir_all(apps_dir.join("Empty.app/Contents")).unwrap();
        fs::create_dir_all(apps_dir.join("Broken.app/Contents")).unwrap();
        fs::write(
            apps_dir.join("Broken.app/Contents/Info.plist"),
            b"not a plist",
        )
        .unwrap();
        fs::create_dir_all(apps_dir.join("Anonymous.app/Contents")).unwrap();
        fs::write(
            apps_dir.join("Anonymous.app/Contents/Info.plist"),
            "<plist version=\"1.0\"><dict><key>CFBundleName</key><string>x</string></dict></plist>",
        )
        .unwrap();
        let apps = discover_apps(&[apps_dir, tmp.path().join("missing")]);
        assert!(apps.is_empty());
        assert_eq!(apps.bundles(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn follows_a_symlink_to_an_app_but_not_to_a_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let elsewhere = tmp.path().join("elsewhere");
        make_app(&elsewhere, "Linked.app", "com.linked.app");
        make_app(&elsewhere.join("folder"), "Hidden.app", "com.hidden.app");
        let apps_dir = tmp.path().join("Applications");
        fs::create_dir_all(&apps_dir).unwrap();
        std::os::unix::fs::symlink(elsewhere.join("Linked.app"), apps_dir.join("Linked.app"))
            .unwrap();
        std::os::unix::fs::symlink(elsewhere.join("folder"), apps_dir.join("folder")).unwrap();
        let apps = discover_apps(&[apps_dir]);
        assert!(apps.has_vendor("com.linked"));
        assert!(!apps.has_vendor("com.hidden"));
    }

    #[test]
    fn from_ids_builds_the_same_set() {
        let apps = InstalledApps::from_ids(["com.example.Editor", "io.mpv"]);
        assert_eq!(apps.bundles(), 2);
        assert!(apps.has_vendor("com.example"));
        assert!(apps.has_vendor("io.mpv"));
        assert!(InstalledApps::from_ids(Vec::<String>::new()).is_empty());
    }
}
```

Patch for `Cargo.toml`, `crates/hx-mac-clean/Cargo.toml`, `crates/hx-mac-clean/src/lib.rs`:

<!-- hx:patch step=4 -->
```diff
diff --git a/Cargo.toml b/Cargo.toml
index 829b2ad..de28fa8 100644
--- a/Cargo.toml
+++ b/Cargo.toml
@@ -23,6 +23,7 @@ anyhow = "1"
 inquire = "0.9"
 indicatif = "0.18"
 serde_json = "1"
+plist = "1.10"
 hx-core = { path = "crates/hx-core" }
 hx-clean = { path = "crates/hx-clean" }
 tempfile = "3.27"
diff --git a/crates/hx-mac-clean/Cargo.toml b/crates/hx-mac-clean/Cargo.toml
index 8aa3e99..14ea4fd 100644
--- a/crates/hx-mac-clean/Cargo.toml
+++ b/crates/hx-mac-clean/Cargo.toml
@@ -9,3 +9,7 @@ publish.workspace = true
 workspace = true
 
 [dependencies]
+plist.workspace = true
+
+[dev-dependencies]
+tempfile.workspace = true
diff --git a/crates/hx-mac-clean/src/lib.rs b/crates/hx-mac-clean/src/lib.rs
index de40070..a86f532 100644
--- a/crates/hx-mac-clean/src/lib.rs
+++ b/crates/hx-mac-clean/src/lib.rs
@@ -1,9 +1,11 @@
 //! Domain logic of `hx mac-clean`. No terminal I/O lives here (ADR-0001).
 
+pub mod apps;
 pub mod bundle_id;
 pub mod locations;
 pub mod model;
 
+pub use apps::{InstalledApps, discover_apps};
 pub use bundle_id::{BundleId, vendor_of};
 pub use locations::{
     LEFTOVER_LOCATIONS, LeftoverLocation, PROTECTED_PREFIXES, STALE_LOCATIONS, StaleLocation,
```

## Appendix E. Step 5: size and age

**`crates/hx-mac-clean/src/survey.rs`**, complete file:

<!-- hx:file step=5 path=crates/hx-mac-clean/src/survey.rs -->
```rust
//! Size and age of one file or directory tree (ADR-0006, "Size and age").

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

/// What one walk over a tree found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Survey {
    /// Disk usage of the path and everything below it.
    pub size_bytes: u64,
    /// Newest modification time of the path and everything below it,
    /// directories included.
    pub newest: Option<SystemTime>,
    /// How many entries could not be read. When this is not zero, the size
    /// and the time are incomplete.
    pub unreadable: usize,
}

impl Survey {
    fn add(&mut self, meta: &fs::Metadata) {
        self.size_bytes += disk_usage(meta);
        self.newest = self.newest.max(meta.modified().ok());
    }
}

/// Walks `path` without following symlinks.
pub fn survey(path: &Path) -> Survey {
    let mut out = Survey::default();
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            out.add(&meta);
            if meta.is_dir() {
                walk(path, &mut out);
            }
        }
        Err(_) => out.unreadable += 1,
    }
    out
}

fn walk(dir: &Path, out: &mut Survey) {
    let Ok(read) = fs::read_dir(dir) else {
        out.unreadable += 1;
        return;
    };
    for entry in read {
        // `DirEntry::metadata` does not follow symlinks.
        let Ok((entry, meta)) = entry.and_then(|e| e.metadata().map(|m| (e, m))) else {
            out.unreadable += 1;
            continue;
        };
        out.add(&meta);
        if meta.is_dir() {
            walk(&entry.path(), out);
        }
    }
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

/// True when `time` is at least `min_age` before `now`. An unknown time and
/// a time in the future are never old enough.
pub fn is_older_than(time: Option<SystemTime>, now: SystemTime, min_age: Duration) -> bool {
    match time.map(|time| now.duration_since(time)) {
        Some(Ok(age)) => age >= min_age,
        _ => false,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const DAY: Duration = Duration::from_secs(86_400);

    /// Sets the modification time of `path` and of everything below it to
    /// `days` days ago. Call it after the tree is complete: creating an
    /// entry in a directory makes that directory look modified again.
    pub(crate) fn age_tree(path: &Path, days: u64) {
        let meta = fs::symlink_metadata(path).unwrap();
        if meta.is_dir() {
            for entry in fs::read_dir(path).unwrap() {
                age_tree(&entry.unwrap().path(), days);
            }
        }
        if !meta.file_type().is_symlink() {
            let time = SystemTime::now() - Duration::from_secs(days * 86_400);
            fs::File::open(path).unwrap().set_modified(time).unwrap();
        }
    }

    pub(crate) fn write(path: &Path, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![7u8; bytes]).unwrap();
    }

    fn days_old(time: Option<SystemTime>) -> u64 {
        SystemTime::now()
            .duration_since(time.expect("no time"))
            .unwrap()
            .as_secs()
            / 86_400
    }

    // Block counts depend on the filesystem, so sizes are compared and never
    // asserted exactly.

    #[test]
    fn sums_sizes_of_a_tree() {
        let tmp = tempfile::tempdir().unwrap();
        let r = tmp.path();
        write(&r.join("big/a/b/f"), 1 << 20);
        write(&r.join("small/f"), 1);
        let big = survey(&r.join("big"));
        let small = survey(&r.join("small"));
        assert!(big.size_bytes >= 1 << 20, "{big:?}");
        assert!(big.size_bytes > small.size_bytes);
        assert_eq!(big.unreadable, 0);
    }

    #[test]
    fn surveys_a_single_file() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("f.plist");
        write(&file, 64 * 1024);
        age_tree(&file, 10);
        let found = survey(&file);
        assert!(found.size_bytes >= 64 * 1024, "{found:?}");
        assert_eq!(days_old(found.newest), 10);
        assert_eq!(found.unreadable, 0);
    }

    #[test]
    fn newest_is_the_youngest_entry_in_the_tree() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("d");
        write(&dir.join("old/f"), 1);
        write(&dir.join("deep/er/recent"), 1);
        age_tree(&dir, 400);
        assert_eq!(days_old(survey(&dir).newest), 400);
        age_tree(&dir.join("deep/er/recent"), 5);
        assert_eq!(days_old(survey(&dir).newest), 5);
    }

    #[test]
    fn directory_times_count() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("d");
        write(&dir.join("sub/f"), 1);
        age_tree(&dir, 400);
        // Removing a file touches only its directory.
        fs::remove_file(dir.join("sub/f")).unwrap();
        assert_eq!(days_old(survey(&dir).newest), 0);
    }

    #[test]
    fn missing_path_is_unreadable() {
        let tmp = tempfile::tempdir().unwrap();
        let found = survey(&tmp.path().join("gone"));
        assert_eq!(found.unreadable, 1);
        assert_eq!(found.size_bytes, 0);
        assert_eq!(found.newest, None);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_not_followed() {
        let tmp = tempfile::tempdir().unwrap();
        let r = tmp.path();
        write(&r.join("outside/big"), 1 << 20);
        fs::create_dir_all(r.join("d")).unwrap();
        std::os::unix::fs::symlink(r.join("outside"), r.join("d/link")).unwrap();
        let found = survey(&r.join("d"));
        assert!(found.size_bytes < 1 << 20, "{found:?}");
        assert_eq!(found.unreadable, 0);
    }

    #[cfg(unix)]
    #[test]
    fn counts_unreadable_directories() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("d");
        write(&dir.join("locked/f"), 1);
        write(&dir.join("open/f"), 1);
        let locked = dir.join("locked");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        // Root reads everything, so there is nothing to observe then.
        let enforced = fs::read_dir(&locked).is_err();
        let found = survey(&dir);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        if enforced {
            assert_eq!(found.unreadable, 1, "{found:?}");
        }
    }

    #[test]
    fn older_than() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        assert!(is_older_than(Some(now - 30 * DAY), now, 30 * DAY));
        assert!(!is_older_than(
            Some(now - 30 * DAY + Duration::from_secs(1)),
            now,
            30 * DAY
        ));
        assert!(is_older_than(Some(now), now, Duration::ZERO));
        assert!(!is_older_than(None, now, Duration::ZERO));
        assert!(!is_older_than(Some(now + DAY), now, Duration::ZERO));
    }
}
```

Patch for `crates/hx-mac-clean/src/lib.rs`:

<!-- hx:patch step=5 -->
```diff
diff --git a/crates/hx-mac-clean/src/lib.rs b/crates/hx-mac-clean/src/lib.rs
index a86f532..c8044ab 100644
--- a/crates/hx-mac-clean/src/lib.rs
+++ b/crates/hx-mac-clean/src/lib.rs
@@ -4,6 +4,7 @@ pub mod apps;
 pub mod bundle_id;
 pub mod locations;
 pub mod model;
+pub mod survey;
 
 pub use apps::{InstalledApps, discover_apps};
 pub use bundle_id::{BundleId, vendor_of};
@@ -12,3 +13,4 @@ pub use locations::{
     is_protected,
 };
 pub use model::{Item, Kind, ScanWarning};
+pub use survey::{Survey, is_older_than, survey};
```

## Appendix F. Step 6: the scan

**`crates/hx-mac-clean/src/scan.rs`**, complete file:

<!-- hx:file step=6 path=crates/hx-mac-clean/src/scan.rs -->
```rust
//! Deciding what in a home directory is a leftover or stale (ADR-0006).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use rayon::prelude::*;

use crate::apps::InstalledApps;
use crate::bundle_id::BundleId;
use crate::locations::{LEFTOVER_LOCATIONS, STALE_LOCATIONS, is_protected};
use crate::model::{Item, Kind, ScanWarning};
use crate::survey::{Survey, is_older_than, survey};

#[derive(Debug, Clone, Copy)]
pub struct ScanOptions<'a> {
    /// The kinds to look for.
    pub kinds: &'a [Kind],
    /// How long an item must have been untouched.
    pub min_age: Duration,
    /// Smallest cache, log, Xcode or installer item to list, in bytes.
    /// Leftovers are listed whatever their size.
    pub min_size: u64,
    pub now: SystemTime,
    /// Entry names that are never offered (see [`is_ignored`]).
    pub ignore: &'a [String],
}

#[derive(Debug, Default)]
pub struct Scan {
    /// Largest first; ties by path.
    pub items: Vec<Item>,
    pub warnings: Vec<ScanWarning>,
    /// Leftovers held back because something of the same vendor changed
    /// within `min_age`.
    pub fresh_leftovers: usize,
    /// False when leftovers were not looked for: the kind was not asked
    /// for, or no installed app is known.
    pub leftovers_searched: bool,
}

/// True when `name` is one of `ignore`, or starts with one of them followed
/// by a dot. Letter case does not matter. So `com.example.tool` also covers
/// `com.example.tool.plist` and `com.example.tool.helper`.
pub fn is_ignored(name: &str, ignore: &[String]) -> bool {
    let name = name.to_ascii_lowercase();
    ignore.iter().any(|ignored| {
        let ignored = ignored.to_ascii_lowercase();
        match name.strip_prefix(ignored.as_str()) {
            Some(rest) => rest.is_empty() || rest.starts_with('.'),
            None => false,
        }
    })
}

/// One entry of a location directory that could become an item.
struct Entry {
    path: PathBuf,
    /// Set when a leftover location recognised an identifier in the name.
    id: Option<BundleId>,
    /// The entry lies in a location that only apps write to.
    evidence: bool,
    /// Set when a stale location of an enabled kind contains the entry.
    stale: Option<Kind>,
}

impl Entry {
    /// The identifier, when no installed app shares its vendor.
    fn orphan(&self, apps: &InstalledApps) -> Option<&BundleId> {
        self.id.as_ref().filter(|id| !apps.has_vendor(id.vendor()))
    }
}

/// What is known about all entries of one vendor without an installed app.
#[derive(Default)]
struct Vendor {
    newest: Option<SystemTime>,
    unreadable: bool,
}

/// Looks through the locations under `home`. Leftovers are searched only
/// when `apps` is not empty: without a list of installed apps, everything
/// would look uninstalled.
pub fn scan(home: &Path, apps: &InstalledApps, opts: &ScanOptions) -> Scan {
    let mut out = Scan {
        leftovers_searched: opts.kinds.contains(&Kind::Leftover) && !apps.is_empty(),
        ..Default::default()
    };
    let Collected { entries, blind } =
        collect(home, opts, out.leftovers_searched, &mut out.warnings);

    // An identifier counts as an app's only when a location that proves it
    // holds an entry for exactly that identifier.
    let proven: HashSet<&str> = entries
        .iter()
        .filter(|entry| entry.evidence)
        .filter_map(|entry| entry.id.as_ref())
        .map(BundleId::key)
        .collect();

    // Only these are walked: what could be a leftover, and what could be
    // stale. Data of installed apps is never measured.
    let targets: Vec<&Entry> = entries
        .iter()
        .filter(|entry| entry.orphan(apps).is_some() || entry.stale.is_some())
        .collect();
    let surveys: Vec<Survey> = targets
        .par_iter()
        .map(|entry| survey(&entry.path))
        .collect();

    // Everything of one vendor is judged together: one recent change, or one
    // unreadable entry, holds all of it back.
    let mut vendors: HashMap<&str, Vendor> = HashMap::new();
    for (entry, found) in targets.iter().zip(&surveys) {
        if let Some(id) = entry.orphan(apps) {
            let vendor = vendors.entry(id.vendor()).or_default();
            vendor.newest = vendor.newest.max(found.newest);
            vendor.unreadable |= found.unreadable > 0;
        }
    }

    for (entry, found) in targets.iter().zip(&surveys) {
        if found.unreadable > 0 {
            out.warnings.push(ScanWarning {
                path: entry.path.clone(),
                message: format!("unreadable entries: {}", found.unreadable),
            });
            continue;
        }
        let leftover = entry.orphan(apps).filter(|id| proven.contains(id.key()));
        if let Some(id) = leftover {
            let vendor = &vendors[id.vendor()];
            if vendor.unreadable || blind {
                continue;
            }
            if is_older_than(vendor.newest, opts.now, opts.min_age) {
                out.items.push(Item {
                    path: entry.path.clone(),
                    kind: Kind::Leftover,
                    bundle_id: Some(id.as_str().to_string()),
                    last_modified: vendor.newest,
                    size_bytes: found.size_bytes,
                });
            } else {
                out.fresh_leftovers += 1;
            }
        } else if let Some(kind) = entry.stale
            && is_older_than(found.newest, opts.now, opts.min_age)
            && found.size_bytes >= opts.min_size
        {
            out.items.push(Item {
                path: entry.path.clone(),
                kind,
                bundle_id: None,
                last_modified: found.newest,
                size_bytes: found.size_bytes,
            });
        }
    }

    out.items.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.path.cmp(&b.path))
    });
    out
}

struct Collected {
    /// Sorted by path.
    entries: Vec<Entry>,
    /// A leftover location could not be listed. What is known about each
    /// vendor is then incomplete, so no leftover is offered.
    blind: bool,
}

/// Lists the locations of the enabled kinds. An entry that lies in a
/// leftover location and in a stale location is returned once, with both
/// facts set.
fn collect(
    home: &Path,
    opts: &ScanOptions,
    leftovers: bool,
    warnings: &mut Vec<ScanWarning>,
) -> Collected {
    let mut entries: BTreeMap<PathBuf, Entry> = BTreeMap::new();
    let mut blind = false;
    if leftovers {
        for location in LEFTOVER_LOCATIONS {
            let dir = home.join(location.dir);
            let listed = list(&dir, opts.ignore, warnings);
            blind |= listed.is_none();
            for (name, path, _) in listed.unwrap_or_default() {
                if let Some(id) = location.identifier(&name) {
                    let entry = Entry {
                        path: path.clone(),
                        id: Some(id),
                        evidence: location.evidence,
                        stale: None,
                    };
                    entries.insert(path, entry);
                }
            }
        }
    }
    for location in STALE_LOCATIONS {
        if !opts.kinds.contains(&location.kind) {
            continue;
        }
        let listed = list(&home.join(location.dir), opts.ignore, warnings);
        for (name, path, is_dir) in listed.unwrap_or_default() {
            if location.accepts(&name, is_dir) {
                let entry = entries.entry(path.clone()).or_insert(Entry {
                    path,
                    id: None,
                    evidence: false,
                    stale: None,
                });
                entry.stale = Some(location.kind);
            }
        }
    }
    Collected {
        entries: entries.into_values().collect(),
        blind,
    }
}

/// The entries of `dir` that may be offered: name, path, and whether the
/// entry is a directory. Symlinks, hidden entries, protected names and
/// ignored names are left out. A missing `dir`, or one that is a symlink,
/// has no entries. `None` means `dir` exists and could not be read; a
/// warning says so.
fn list(
    dir: &Path,
    ignore: &[String],
    warnings: &mut Vec<ScanWarning>,
) -> Option<Vec<(String, PathBuf, bool)>> {
    let is_real_dir = fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_dir());
    if !is_real_dir {
        return Some(Vec::new());
    }
    let read = match fs::read_dir(dir) {
        Ok(read) => read,
        Err(err) => {
            // Two tables can name the same directory; warn once.
            if !warnings.iter().any(|warning| warning.path == dir) {
                warnings.push(ScanWarning {
                    path: dir.to_path_buf(),
                    message: err.to_string(),
                });
            }
            return None;
        }
    };
    let mut listed = Vec::new();
    for entry in read.flatten() {
        // `DirEntry::file_type` does not follow symlinks.
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || is_protected(&name) || is_ignored(&name, ignore) {
            continue;
        }
        listed.push((name, entry.path(), file_type.is_dir()));
    }
    Some(listed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::survey::tests::{DAY, age_tree, write};
    use tempfile::TempDir;

    const MIB: usize = 1 << 20;

    fn options<'a>(kinds: &'a [Kind], ignore: &'a [String]) -> ScanOptions<'a> {
        ScanOptions {
            kinds,
            min_age: 30 * DAY,
            min_size: MIB as u64,
            now: SystemTime::now(),
            ignore,
        }
    }

    fn scan_all(home: &Path, apps: &InstalledApps) -> Scan {
        scan(home, apps, &options(&Kind::ALL, &[]))
    }

    /// `(path relative to home, kind)` of every item, sorted by path.
    fn found(home: &Path, scan: &Scan) -> Vec<(String, Kind)> {
        let mut found: Vec<(String, Kind)> = scan
            .items
            .iter()
            .map(|item| {
                let relative = item.path.strip_prefix(home).unwrap();
                (relative.to_string_lossy().into_owned(), item.kind)
            })
            .collect();
        found.sort();
        found
    }

    fn installed() -> InstalledApps {
        InstalledApps::from_ids(["com.kept.player"])
    }

    /// A home with one uninstalled app (`com.gone.editor`), one installed
    /// app (`com.kept.player`) and a tool without an app (`io.tool.cli`).
    /// Everything is 400 days old.
    fn home() -> TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let lib = tmp.path().join("Library");
        write(&lib.join("Preferences/com.gone.editor.plist"), 100);
        write(&lib.join("Preferences/com.kept.player.plist"), 100);
        write(&lib.join("Preferences/com.apple.finder.plist"), 100);
        write(&lib.join("Preferences/loginwindow.plist"), 100);
        write(
            &lib.join("Saved Application State/com.gone.editor.savedState/windows.plist"),
            100,
        );
        write(
            &lib.join("Application Support/com.gone.editor/data.db"),
            100,
        );
        write(
            &lib.join("Application Support/com.kept.player/library.db"),
            100,
        );
        write(
            &lib.join("Application Support/io.tool.cli/config.toml"),
            100,
        );
        write(&lib.join("Application Support/Plain Name/data"), 100);
        write(&lib.join("Caches/com.gone.editor/blob"), 2 * MIB);
        write(&lib.join("Caches/com.kept.player/blob"), 2 * MIB);
        write(&lib.join("Caches/io.tool.cli/blob"), 2 * MIB);
        write(&lib.join("Caches/com.apple.Safari/blob"), 2 * MIB);
        write(&lib.join("Caches/Homebrew/bottle.tar.gz"), 2 * MIB);
        write(&lib.join("Caches/tiny/blob"), 100);
        write(&lib.join("Logs/OldApp/app.log"), 2 * MIB);
        write(
            &lib.join("Developer/Xcode/DerivedData/Proj-abc/build.o"),
            2 * MIB,
        );
        write(&tmp.path().join("Downloads/Editor-1.0.dmg"), 2 * MIB);
        write(&tmp.path().join("Downloads/notes.txt"), 2 * MIB);
        age_tree(tmp.path(), 400);
        tmp
    }

    #[test]
    fn finds_leftovers_and_stale_items() {
        let tmp = home();
        let result = scan_all(tmp.path(), &installed());
        assert_eq!(
            found(tmp.path(), &result),
            [
                ("Downloads/Editor-1.0.dmg".to_string(), Kind::Installer),
                (
                    "Library/Application Support/com.gone.editor".to_string(),
                    Kind::Leftover
                ),
                ("Library/Caches/Homebrew".to_string(), Kind::Cache),
                ("Library/Caches/com.gone.editor".to_string(), Kind::Leftover),
                ("Library/Caches/com.kept.player".to_string(), Kind::Cache),
                ("Library/Caches/io.tool.cli".to_string(), Kind::Cache),
                (
                    "Library/Developer/Xcode/DerivedData/Proj-abc".to_string(),
                    Kind::Xcode
                ),
                ("Library/Logs/OldApp".to_string(), Kind::Log),
                (
                    "Library/Preferences/com.gone.editor.plist".to_string(),
                    Kind::Leftover
                ),
                (
                    "Library/Saved Application State/com.gone.editor.savedState".to_string(),
                    Kind::Leftover
                ),
            ]
        );
        assert!(result.warnings.is_empty(), "{:?}", result.warnings);
        assert_eq!(result.fresh_leftovers, 0);
        assert!(result.leftovers_searched);
    }

    #[test]
    fn leftovers_carry_the_identifier_and_stale_items_do_not() {
        let tmp = home();
        let result = scan_all(tmp.path(), &installed());
        for item in &result.items {
            match item.kind {
                Kind::Leftover => assert_eq!(item.bundle_id.as_deref(), Some("com.gone.editor")),
                _ => assert_eq!(item.bundle_id, None, "{item:?}"),
            }
            assert!(item.last_modified.is_some(), "{item:?}");
        }
    }

    #[test]
    fn items_are_sorted_largest_first() {
        let tmp = home();
        let result = scan_all(tmp.path(), &installed());
        let sizes: Vec<u64> = result.items.iter().map(|item| item.size_bytes).collect();
        let mut sorted = sizes.clone();
        sorted.sort_by(|a, b| b.cmp(a));
        assert_eq!(sizes, sorted);
        // The small leftovers are listed although they are below min_size.
        assert!(sizes.last().unwrap() < &(MIB as u64));
    }

    #[test]
    fn an_installed_vendor_keeps_all_its_identifiers() {
        let tmp = home();
        let lib = tmp.path().join("Library");
        write(&lib.join("Preferences/com.kept.updater.plist"), 100);
        write(&lib.join("Application Support/com.kept.updater/state"), 100);
        age_tree(&lib.join("Preferences/com.kept.updater.plist"), 400);
        age_tree(&lib.join("Application Support/com.kept.updater"), 400);
        let result = scan_all(tmp.path(), &installed());
        assert!(
            !found(tmp.path(), &result)
                .iter()
                .any(|(path, _)| path.contains("com.kept.updater")),
            "{:?}",
            result.items
        );
    }

    #[test]
    fn an_identifier_without_proof_is_not_a_leftover() {
        let tmp = home();
        let result = scan_all(tmp.path(), &installed());
        let paths = found(tmp.path(), &result);
        // io.tool.cli has no entry in a location that proves an app, so its
        // data stays, and its cache is an ordinary cache.
        assert!(
            !paths
                .iter()
                .any(|(p, _)| p.contains("Application Support/io.tool.cli"))
        );
        assert!(paths.contains(&("Library/Caches/io.tool.cli".to_string(), Kind::Cache)));
    }

    #[test]
    fn a_recent_change_holds_back_the_whole_vendor() {
        let tmp = home();
        let lib = tmp.path().join("Library");
        // Another identifier of the same vendor was touched yesterday.
        write(&lib.join("Caches/com.gone.helper/blob"), 2 * MIB);
        age_tree(&lib.join("Caches/com.gone.helper"), 1);
        let result = scan_all(tmp.path(), &installed());
        let paths = found(tmp.path(), &result);
        assert!(
            !paths.iter().any(|(_, kind)| *kind == Kind::Leftover),
            "{paths:?}"
        );
        // The four entries of com.gone.editor were held back.
        assert_eq!(result.fresh_leftovers, 4);
        // Stale items of other vendors are not affected.
        assert!(paths.contains(&("Library/Caches/Homebrew".to_string(), Kind::Cache)));
        // The held-back cache is not offered as an ordinary cache either.
        assert!(
            !paths
                .iter()
                .any(|(p, _)| p == "Library/Caches/com.gone.editor")
        );

        // With no age limit everything is listed again.
        let kinds = Kind::ALL;
        let mut opts = options(&kinds, &[]);
        opts.min_age = Duration::ZERO;
        let result = scan(tmp.path(), &installed(), &opts);
        assert_eq!(result.fresh_leftovers, 0);
        assert!(found(tmp.path(), &result).contains(&(
            "Library/Preferences/com.gone.editor.plist".to_string(),
            Kind::Leftover
        )));
    }

    #[test]
    fn stale_items_need_age_and_size() {
        let tmp = home();
        let lib = tmp.path().join("Library");
        write(&lib.join("Caches/fresh/blob"), 2 * MIB);
        let result = scan_all(tmp.path(), &installed());
        let paths = found(tmp.path(), &result);
        assert!(!paths.iter().any(|(p, _)| p == "Library/Caches/fresh"));
        assert!(!paths.iter().any(|(p, _)| p == "Library/Caches/tiny"));

        let kinds = Kind::ALL;
        let mut opts = options(&kinds, &[]);
        opts.min_age = Duration::ZERO;
        opts.min_size = 0;
        let result = scan(tmp.path(), &installed(), &opts);
        let paths = found(tmp.path(), &result);
        assert!(paths.contains(&("Library/Caches/fresh".to_string(), Kind::Cache)));
        assert!(paths.contains(&("Library/Caches/tiny".to_string(), Kind::Cache)));
    }

    #[test]
    fn only_the_requested_kinds_are_searched() {
        let tmp = home();
        let result = scan(tmp.path(), &installed(), &options(&[Kind::Log], &[]));
        assert_eq!(
            found(tmp.path(), &result),
            [("Library/Logs/OldApp".to_string(), Kind::Log)]
        );
        assert!(!result.leftovers_searched);

        // Without the leftover kind, an uninstalled app's cache is a cache.
        let result = scan(tmp.path(), &installed(), &options(&[Kind::Cache], &[]));
        assert!(
            found(tmp.path(), &result)
                .contains(&("Library/Caches/com.gone.editor".to_string(), Kind::Cache))
        );

        // Without the cache kind, it is still a leftover.
        let result = scan(tmp.path(), &installed(), &options(&[Kind::Leftover], &[]));
        let paths = found(tmp.path(), &result);
        assert_eq!(paths.len(), 4, "{paths:?}");
        assert!(paths.iter().all(|(_, kind)| *kind == Kind::Leftover));
    }

    #[test]
    fn no_installed_apps_means_no_leftovers() {
        let tmp = home();
        let result = scan_all(tmp.path(), &InstalledApps::default());
        let paths = found(tmp.path(), &result);
        assert!(!result.leftovers_searched);
        assert!(
            !paths.iter().any(|(_, kind)| *kind == Kind::Leftover),
            "{paths:?}"
        );
        assert!(paths.contains(&("Library/Caches/com.gone.editor".to_string(), Kind::Cache)));
    }

    #[test]
    fn protected_and_ignored_names_are_never_offered() {
        let tmp = home();
        let result = scan_all(tmp.path(), &installed());
        assert!(
            !found(tmp.path(), &result)
                .iter()
                .any(|(p, _)| p.contains("com.apple.")),
        );

        let ignore = ["com.gone.editor".to_string(), "homebrew".to_string()];
        let result = scan(tmp.path(), &installed(), &options(&Kind::ALL, &ignore));
        let paths = found(tmp.path(), &result);
        assert!(!paths.iter().any(|(p, _)| p.contains("com.gone.editor")));
        assert!(!paths.iter().any(|(p, _)| p.contains("Homebrew")));
        assert!(paths.contains(&("Library/Logs/OldApp".to_string(), Kind::Log)));
    }

    #[test]
    fn is_ignored_matches_whole_names_and_dotted_prefixes() {
        let ignore = ["com.example.tool".to_string(), "Homebrew".to_string()];
        for name in [
            "com.example.tool",
            "com.example.tool.plist",
            "COM.Example.Tool.savedState",
            "com.example.tool.helper",
            "homebrew",
        ] {
            assert!(is_ignored(name, &ignore), "{name}");
        }
        for name in ["com.example.toolbox", "com.example", "Homebrew-cask", "pip"] {
            assert!(!is_ignored(name, &ignore), "{name}");
        }
        assert!(!is_ignored("anything", &[]));
    }

    #[test]
    fn hidden_entries_and_missing_locations_are_passed_over() {
        let tmp = tempfile::tempdir().unwrap();
        write(&tmp.path().join("Library/Caches/.hidden/blob"), 2 * MIB);
        age_tree(tmp.path(), 400);
        let result = scan_all(tmp.path(), &installed());
        assert!(result.items.is_empty(), "{:?}", result.items);
        assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_never_offered_or_followed() {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let outside = tmp.path().join("outside");
        write(&outside.join("cache/blob"), 2 * MIB);
        write(&outside.join("logs/app/log"), 2 * MIB);
        fs::create_dir_all(home.join("Library/Caches")).unwrap();
        // An entry that is a symlink, and a whole location that is one.
        symlink(outside.join("cache"), home.join("Library/Caches/linked")).unwrap();
        symlink(outside.join("logs"), home.join("Library/Logs")).unwrap();
        age_tree(&outside, 400);
        let result = scan_all(&home, &installed());
        assert!(result.items.is_empty(), "{:?}", result.items);
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_entry_becomes_a_warning() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = home();
        let lib = tmp.path().join("Library");
        let locked = lib.join("Application Support/com.gone.editor");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        let enforced = fs::read_dir(&locked).is_err();
        let result = scan_all(tmp.path(), &installed());
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        if !enforced {
            return; // running as root
        }
        assert_eq!(result.warnings.len(), 1, "{:?}", result.warnings);
        assert_eq!(result.warnings[0].path, locked);
        // Nothing of that vendor is offered, and nothing counts as fresh.
        let paths = found(tmp.path(), &result);
        assert!(
            !paths.iter().any(|(_, kind)| *kind == Kind::Leftover),
            "{paths:?}"
        );
        assert_eq!(result.fresh_leftovers, 0);
        assert!(paths.contains(&("Library/Logs/OldApp".to_string(), Kind::Log)));
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_location_becomes_one_warning() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = home();
        // Library/Caches is in both tables.
        let caches = tmp.path().join("Library/Caches");
        fs::set_permissions(&caches, fs::Permissions::from_mode(0o000)).unwrap();
        let enforced = fs::read_dir(&caches).is_err();
        let result = scan_all(tmp.path(), &installed());
        fs::set_permissions(&caches, fs::Permissions::from_mode(0o755)).unwrap();
        if !enforced {
            return; // running as root
        }
        assert_eq!(result.warnings.len(), 1, "{:?}", result.warnings);
        assert_eq!(result.warnings[0].path, caches);
        // Library/Caches is a leftover location too. Without it, what is
        // known about each vendor is incomplete, so no leftover is offered.
        let paths = found(tmp.path(), &result);
        assert!(
            !paths.iter().any(|(_, kind)| *kind == Kind::Leftover),
            "{paths:?}"
        );
        assert!(
            found(tmp.path(), &result).contains(&("Library/Logs/OldApp".to_string(), Kind::Log))
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_leftover_location_holds_back_every_leftover() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = home();
        let prefs = tmp.path().join("Library/Preferences");
        fs::set_permissions(&prefs, fs::Permissions::from_mode(0o000)).unwrap();
        let enforced = fs::read_dir(&prefs).is_err();
        let result = scan_all(tmp.path(), &installed());
        fs::set_permissions(&prefs, fs::Permissions::from_mode(0o755)).unwrap();
        if !enforced {
            return; // running as root
        }
        assert_eq!(result.warnings.len(), 1, "{:?}", result.warnings);
        assert_eq!(result.warnings[0].path, prefs);
        let paths = found(tmp.path(), &result);
        assert!(
            !paths.iter().any(|(_, kind)| *kind == Kind::Leftover),
            "{paths:?}"
        );
        // The saved state still proves the app, so its cache is not offered
        // as an ordinary cache either.
        assert!(
            !paths
                .iter()
                .any(|(p, _)| p == "Library/Caches/com.gone.editor"),
            "{paths:?}"
        );
        assert!(paths.contains(&("Library/Caches/Homebrew".to_string(), Kind::Cache)));
        assert!(result.leftovers_searched);
    }
}
```

Patch for `crates/hx-mac-clean/Cargo.toml`, `crates/hx-mac-clean/src/lib.rs`:

<!-- hx:patch step=6 -->
```diff
diff --git a/crates/hx-mac-clean/Cargo.toml b/crates/hx-mac-clean/Cargo.toml
index 14ea4fd..27268b4 100644
--- a/crates/hx-mac-clean/Cargo.toml
+++ b/crates/hx-mac-clean/Cargo.toml
@@ -10,6 +10,7 @@ workspace = true
 
 [dependencies]
 plist.workspace = true
+rayon.workspace = true
 
 [dev-dependencies]
 tempfile.workspace = true
diff --git a/crates/hx-mac-clean/src/lib.rs b/crates/hx-mac-clean/src/lib.rs
index c8044ab..6598ecd 100644
--- a/crates/hx-mac-clean/src/lib.rs
+++ b/crates/hx-mac-clean/src/lib.rs
@@ -4,6 +4,7 @@ pub mod apps;
 pub mod bundle_id;
 pub mod locations;
 pub mod model;
+pub mod scan;
 pub mod survey;
 
 pub use apps::{InstalledApps, discover_apps};
@@ -13,4 +14,5 @@ pub use locations::{
     is_protected,
 };
 pub use model::{Item, Kind, ScanWarning};
+pub use scan::{Scan, ScanOptions, is_ignored, scan};
 pub use survey::{Survey, is_older_than, survey};
```

## Appendix G. Step 7: deletion

**`crates/hx-mac-clean/src/delete.rs`**, complete file:

<!-- hx:file step=7 path=crates/hx-mac-clean/src/delete.rs -->
```rust
//! Permanent removal of a confirmed item (ADR-0007).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::locations::{LEFTOVER_LOCATIONS, STALE_LOCATIONS, is_protected};

// Each message is complete in itself: no variant reports a source, so the
// text is the same whether an error is printed alone or as part of a chain.
#[derive(Debug, thiserror::Error)]
pub enum DeleteError {
    #[error("{} is not an entry of a scanned directory below {}", path.display(), home.display())]
    OutsideLocations { path: PathBuf, home: PathBuf },
    #[error("{} has a protected or hidden name", .0.display())]
    Protected(PathBuf),
    #[error("{} is a symbolic link", .0.display())]
    Symlink(PathBuf),
    #[error("{0}")]
    Io(io::Error),
}

/// Deletes `path` for good: a file, or a directory with everything in it.
///
/// The scan only offers entries of the known locations, but this function
/// does not rely on that. It checks again that `path` lies directly inside
/// one of the locations below `home`, that its name is neither protected nor
/// hidden, and that it is not a symlink. `home` must be the path the items
/// were found under.
pub fn delete(home: &Path, path: &Path) -> Result<(), DeleteError> {
    let name = location_entry_name(home, path).ok_or_else(|| DeleteError::OutsideLocations {
        path: path.to_path_buf(),
        home: home.to_path_buf(),
    })?;
    if name.starts_with('.') || is_protected(&name) {
        return Err(DeleteError::Protected(path.to_path_buf()));
    }
    let meta = fs::symlink_metadata(path).map_err(DeleteError::Io)?;
    if meta.file_type().is_symlink() {
        return Err(DeleteError::Symlink(path.to_path_buf()));
    }
    if meta.is_dir() {
        // Symlinks inside the directory are removed, not followed.
        fs::remove_dir_all(path).map_err(DeleteError::Io)
    } else {
        fs::remove_file(path).map_err(DeleteError::Io)
    }
}

/// The file name of `path`, when `path` is `<home>/<location>/<name>` for one
/// of the locations. Paths are compared component by component, so a path
/// with `..` in it never qualifies.
fn location_entry_name(home: &Path, path: &Path) -> Option<String> {
    let parent = path.parent()?;
    let name = path.file_name()?;
    let leftover = LEFTOVER_LOCATIONS.iter().map(|location| location.dir);
    let stale = STALE_LOCATIONS.iter().map(|location| location.dir);
    leftover
        .chain(stale)
        .any(|dir| parent == home.join(dir))
        .then(|| name.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn home() -> TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let lib = tmp.path().join("Library");
        fs::create_dir_all(lib.join("Caches/com.gone.editor/sub")).unwrap();
        fs::write(lib.join("Caches/com.gone.editor/sub/blob"), b"data").unwrap();
        fs::create_dir_all(lib.join("Caches/Homebrew")).unwrap();
        fs::create_dir_all(lib.join("Preferences")).unwrap();
        fs::write(lib.join("Preferences/com.gone.editor.plist"), b"prefs").unwrap();
        fs::write(lib.join("Preferences/com.apple.finder.plist"), b"prefs").unwrap();
        fs::create_dir_all(lib.join("Application Support/com.gone.editor/deep")).unwrap();
        fs::create_dir_all(lib.join("Mail/V10")).unwrap();
        fs::create_dir_all(tmp.path().join("Downloads")).unwrap();
        fs::write(tmp.path().join("Downloads/Editor.dmg"), b"image").unwrap();
        fs::create_dir_all(tmp.path().join("Documents/work")).unwrap();
        tmp
    }

    #[test]
    fn deletes_a_directory_and_keeps_its_siblings() {
        let tmp = home();
        let caches = tmp.path().join("Library/Caches");
        delete(tmp.path(), &caches.join("com.gone.editor")).unwrap();
        assert!(!caches.join("com.gone.editor").exists());
        assert!(caches.join("Homebrew").is_dir());
        assert!(caches.is_dir());
    }

    #[test]
    fn deletes_a_file() {
        let tmp = home();
        let prefs = tmp.path().join("Library/Preferences");
        delete(tmp.path(), &prefs.join("com.gone.editor.plist")).unwrap();
        assert!(!prefs.join("com.gone.editor.plist").exists());
        assert!(prefs.join("com.apple.finder.plist").exists());

        let downloads = tmp.path().join("Downloads");
        delete(tmp.path(), &downloads.join("Editor.dmg")).unwrap();
        assert!(!downloads.join("Editor.dmg").exists());
        assert!(downloads.is_dir());
    }

    #[test]
    fn refuses_everything_that_is_not_an_entry_of_a_location() {
        let tmp = home();
        let h = tmp.path();
        let other = tempfile::tempdir().unwrap();
        fs::create_dir_all(other.path().join("Library/Caches/x")).unwrap();
        for path in [
            // The home directory, a location itself, and their parents.
            h.to_path_buf(),
            h.join("Library"),
            h.join("Library/Caches"),
            h.join("Downloads"),
            // Not a location.
            h.join("Documents/work"),
            h.join("Library/Mail/V10"),
            // Deeper than an entry.
            h.join("Library/Application Support/com.gone.editor/deep"),
            // Looks like an entry, but reaches it through `..`.
            h.join("Library/Caches/../Caches/Homebrew"),
            h.join("Library/Caches/Homebrew/.."),
            // An entry of a location below another home directory.
            other.path().join("Library/Caches/x"),
        ] {
            let err = delete(h, &path).unwrap_err();
            assert!(
                matches!(err, DeleteError::OutsideLocations { .. }),
                "{}: {err:?}",
                path.display()
            );
        }
        for kept in [
            "Library/Caches/Homebrew",
            "Library/Caches/com.gone.editor/sub/blob",
            "Library/Application Support/com.gone.editor/deep",
            "Library/Mail/V10",
            "Documents/work",
        ] {
            assert!(h.join(kept).exists(), "{kept} is gone");
        }
        assert!(other.path().join("Library/Caches/x").exists());
    }

    #[test]
    fn refuses_protected_and_hidden_names() {
        let tmp = home();
        let lib = tmp.path().join("Library");
        fs::create_dir_all(lib.join("Caches/.hidden")).unwrap();
        for path in [
            lib.join("Preferences/com.apple.finder.plist"),
            lib.join("Caches/.hidden"),
        ] {
            let err = delete(tmp.path(), &path).unwrap_err();
            assert!(matches!(err, DeleteError::Protected(_)), "{err:?}");
            assert!(path.exists());
        }
    }

    #[test]
    fn missing_path_is_an_error() {
        let tmp = home();
        let err = delete(tmp.path(), &tmp.path().join("Library/Logs/gone")).unwrap_err();
        assert!(matches!(err, DeleteError::Io(_)), "{err:?}");
        // The reason is part of the message, once.
        let message = err.to_string();
        assert_eq!(message.matches("(os error").count(), 1, "{message}");
        assert!(std::error::Error::source(&err).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_is_refused_and_its_target_stays() {
        use std::os::unix::fs::symlink;
        let tmp = home();
        let link = tmp.path().join("Library/Caches/link");
        symlink(tmp.path().join("Documents"), &link).unwrap();
        let err = delete(tmp.path(), &link).unwrap_err();
        assert!(matches!(err, DeleteError::Symlink(_)), "{err:?}");
        assert!(link.symlink_metadata().is_ok());
        assert!(tmp.path().join("Documents/work").is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_inside_a_directory_are_not_followed() {
        use std::os::unix::fs::symlink;
        let tmp = home();
        let item = tmp.path().join("Library/Caches/com.gone.editor");
        symlink(tmp.path().join("Documents"), item.join("docs")).unwrap();
        delete(tmp.path(), &item).unwrap();
        assert!(!item.exists());
        assert!(tmp.path().join("Documents/work").is_dir());
    }
}
```

Patch for `crates/hx-mac-clean/Cargo.toml`, `crates/hx-mac-clean/src/lib.rs`:

<!-- hx:patch step=7 -->
```diff
diff --git a/crates/hx-mac-clean/Cargo.toml b/crates/hx-mac-clean/Cargo.toml
index 27268b4..cec8a12 100644
--- a/crates/hx-mac-clean/Cargo.toml
+++ b/crates/hx-mac-clean/Cargo.toml
@@ -11,6 +11,7 @@ workspace = true
 [dependencies]
 plist.workspace = true
 rayon.workspace = true
+thiserror.workspace = true
 
 [dev-dependencies]
 tempfile.workspace = true
diff --git a/crates/hx-mac-clean/src/lib.rs b/crates/hx-mac-clean/src/lib.rs
index 6598ecd..320dcc4 100644
--- a/crates/hx-mac-clean/src/lib.rs
+++ b/crates/hx-mac-clean/src/lib.rs
@@ -2,6 +2,7 @@
 
 pub mod apps;
 pub mod bundle_id;
+pub mod delete;
 pub mod locations;
 pub mod model;
 pub mod scan;
@@ -9,6 +10,7 @@ pub mod survey;
 
 pub use apps::{InstalledApps, discover_apps};
 pub use bundle_id::{BundleId, vendor_of};
+pub use delete::{DeleteError, delete};
 pub use locations::{
     LEFTOVER_LOCATIONS, LeftoverLocation, PROTECTED_PREFIXES, STALE_LOCATIONS, StaleLocation,
     is_protected,
```

## Appendix H. Step 8: the config section

**`crates/hx-mac-clean/src/config.rs`**, complete file:

<!-- hx:file step=8 path=crates/hx-mac-clean/src/config.rs -->
```rust
//! The `[mac-clean]` section of the config file.

use std::path::PathBuf;

use serde::Deserialize;

use crate::model::Kind;

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MacCleanConfig {
    /// Kinds that are not searched unless `--kind` asks for them.
    #[serde(default)]
    pub disable: Vec<String>,
    /// Entry names that are never offered (see [`crate::is_ignored`]).
    #[serde(default)]
    pub ignore: Vec<String>,
    /// More directories to search for installed apps.
    #[serde(default)]
    pub app_dirs: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("unknown kind \"{name}\" in mac-clean.disable; valid kinds: {valid}")]
    UnknownKind { name: String, valid: String },
    #[error("invalid entry \"{0}\" in mac-clean.ignore: expected a file name without \"/\"")]
    InvalidIgnore(String),
    #[error("mac-clean.app_dirs entry \"{}\" is not an absolute path", .0.display())]
    RelativeAppDir(PathBuf),
}

impl MacCleanConfig {
    /// The kinds that are searched when `--kind` is not given: all of them,
    /// in the order of [`Kind::ALL`], without those in `disable`. Also
    /// checks `ignore` and `app_dirs`, so every mistake in the section is
    /// reported before anything is scanned.
    pub fn enabled_kinds(&self) -> Result<Vec<Kind>, ConfigError> {
        let mut disabled = Vec::new();
        for name in &self.disable {
            let kind = Kind::from_name(name).ok_or_else(|| ConfigError::UnknownKind {
                name: name.clone(),
                valid: Kind::names(),
            })?;
            disabled.push(kind);
        }
        for name in &self.ignore {
            if name.is_empty() || name.contains('/') {
                return Err(ConfigError::InvalidIgnore(name.clone()));
            }
        }
        for dir in &self.app_dirs {
            if !dir.is_absolute() {
                return Err(ConfigError::RelativeAppDir(dir.clone()));
            }
        }
        Ok(Kind::ALL
            .into_iter()
            .filter(|kind| !disabled.contains(kind))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_enables_every_kind() {
        let config = MacCleanConfig::default();
        assert_eq!(config.enabled_kinds().unwrap(), Kind::ALL);
    }

    #[test]
    fn parses_from_toml() {
        let text = "disable = [\"installer\", \"log\"]\n\
                    ignore = [\"com.example.tool\", \"Homebrew\"]\n\
                    app_dirs = [\"/Volumes/Data/Applications\"]\n";
        let config: MacCleanConfig = toml::from_str(text).unwrap();
        assert_eq!(
            config.enabled_kinds().unwrap(),
            [Kind::Leftover, Kind::Cache, Kind::Xcode]
        );
        assert_eq!(config.ignore, ["com.example.tool", "Homebrew"]);
        assert_eq!(
            config.app_dirs,
            [PathBuf::from("/Volumes/Data/Applications")]
        );

        let with_unknown = format!("colour = true\n{text}");
        assert!(toml::from_str::<MacCleanConfig>(&with_unknown).is_err());
    }

    #[test]
    fn unknown_kind_is_an_error() {
        let config = MacCleanConfig {
            disable: vec!["caches".into()],
            ..Default::default()
        };
        let err = config.enabled_kinds().unwrap_err();
        assert_eq!(
            err.to_string(),
            "unknown kind \"caches\" in mac-clean.disable; \
             valid kinds: leftover, cache, log, xcode, installer"
        );
    }

    #[test]
    fn invalid_ignore_entries_are_errors() {
        for bad in ["", "Library/Caches/pip", "/abs"] {
            let config = MacCleanConfig {
                ignore: vec![bad.into()],
                ..Default::default()
            };
            assert_eq!(
                config.enabled_kinds(),
                Err(ConfigError::InvalidIgnore(bad.into())),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn relative_app_dir_is_an_error() {
        let config = MacCleanConfig {
            app_dirs: vec![PathBuf::from("Applications")],
            ..Default::default()
        };
        assert_eq!(
            config.enabled_kinds(),
            Err(ConfigError::RelativeAppDir(PathBuf::from("Applications")))
        );
    }
}
```

Patch for `crates/hx-mac-clean/Cargo.toml`, `crates/hx-mac-clean/src/lib.rs`:

<!-- hx:patch step=8 -->
```diff
diff --git a/crates/hx-mac-clean/Cargo.toml b/crates/hx-mac-clean/Cargo.toml
index cec8a12..0efaab7 100644
--- a/crates/hx-mac-clean/Cargo.toml
+++ b/crates/hx-mac-clean/Cargo.toml
@@ -11,7 +11,9 @@ workspace = true
 [dependencies]
 plist.workspace = true
 rayon.workspace = true
+serde.workspace = true
 thiserror.workspace = true
 
 [dev-dependencies]
 tempfile.workspace = true
+toml.workspace = true
diff --git a/crates/hx-mac-clean/src/lib.rs b/crates/hx-mac-clean/src/lib.rs
index 320dcc4..60e1257 100644
--- a/crates/hx-mac-clean/src/lib.rs
+++ b/crates/hx-mac-clean/src/lib.rs
@@ -2,6 +2,7 @@
 
 pub mod apps;
 pub mod bundle_id;
+pub mod config;
 pub mod delete;
 pub mod locations;
 pub mod model;
@@ -10,6 +11,7 @@ pub mod survey;
 
 pub use apps::{InstalledApps, discover_apps};
 pub use bundle_id::{BundleId, vendor_of};
+pub use config::{ConfigError, MacCleanConfig};
 pub use delete::{DeleteError, delete};
 pub use locations::{
     LEFTOVER_LOCATIONS, LeftoverLocation, PROTECTED_PREFIXES, STALE_LOCATIONS, StaleLocation,
```

## Appendix I. Step 9: the command

### I.1 The command module

**`crates/hx/src/commands/mac_clean/mod.rs`**, complete file:

<!-- hx:file step=9 path=crates/hx/src/commands/mac_clean/mod.rs -->
```rust
//! `hx mac-clean`: the pipeline of plan US-02, section 4.2.

mod dirs;
mod render;
mod report;

use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, SystemTime};

use anyhow::Context;
use hx_mac_clean::{Kind, Scan, ScanOptions, discover_apps, scan};

use crate::cli::{MacCleanArgs, usage_error};
use crate::config::Config;
use crate::ui::mode::{Mode, all_terminals, resolve_mode};
use crate::ui::progress::spinner;
use crate::ui::prompt::{self, Selection, TerminalPrompter, Wording};
use crate::ui::text::{RenderContext, plural};
use dirs::{DirInputs, Dirs};
use report::{Outcome, Summary};

/// The nouns of the questions `hx mac-clean` asks.
const WORDING: Wording = Wording {
    one: "item",
    many: "items",
    pick: "Select items to delete",
};

pub fn run(args: &MacCleanArgs, config: &Config) -> anyhow::Result<ExitCode> {
    let mode = resolve_mode(args.dry_run, args.yes, false, all_terminals())
        .unwrap_or_else(|message| usage_error(message));
    let Dirs {
        home,
        apps: app_dirs,
    } = dirs::resolve(DirInputs {
        is_macos: cfg!(target_os = "macos"),
        home: args.home.as_deref(),
        apps: &args.apps,
        env_home: std::env::var_os("HOME").map(PathBuf::from),
        config_app_dirs: &config.mac_clean.app_dirs,
    })
    .unwrap_or_else(|message| usage_error(message));
    let show_progress = io::stderr().is_terminal();

    let kinds = effective_kinds(&args.kinds, config.mac_clean.enabled_kinds()?);
    let home =
        fs::canonicalize(&home).with_context(|| format!("cannot scan {}", home.display()))?;
    if !home.join("Library").is_dir() {
        anyhow::bail!(
            "cannot scan {}: it has no Library directory, so it is not a macOS home directory",
            home.display()
        );
    }
    // Directories named with --apps must exist: a mistyped one would make
    // installed apps look uninstalled.
    for dir in &args.apps {
        fs::read_dir(dir)
            .with_context(|| format!("cannot read app directory {}", dir.display()))?;
    }

    let progress = spinner(show_progress, "Looking for installed apps…".to_string());
    let apps = discover_apps(&app_dirs);
    progress.set_message("Scanning the home directory…");
    let now = SystemTime::now();
    let found = scan(
        &home,
        &apps,
        &ScanOptions {
            kinds: &kinds,
            min_age: args.older_than,
            min_size: args.min_size,
            now,
            ignore: &config.mac_clean.ignore,
        },
    );
    progress.finish_and_clear();

    // Paths are shown relative to the scanned home directory, as `~/...`.
    let ctx = RenderContext {
        now,
        cwd: None,
        home: Some(&home),
    };
    let wanted_leftovers = kinds.contains(&Kind::Leftover);
    let notes = notes(&found, wanted_leftovers, &app_dirs, args.older_than, &ctx);

    let items = &found.items;
    let table = render::table(items, &ctx);
    if items.is_empty() {
        println!("Nothing to clean.");
        print_notes(&notes);
        return Ok(ExitCode::SUCCESS);
    }
    println!("{}", table.header);
    for row in &table.rows {
        println!("{row}");
    }
    println!();
    let total: u64 = items.iter().map(|item| item.size_bytes).sum();
    println!("{}", render::found_line(items.len(), total));
    print_notes(&notes);

    let selected: Vec<usize> = match mode {
        Mode::DryRun => Vec::new(),
        Mode::DeleteAll => (0..items.len()).collect(),
        Mode::Interactive => {
            io::stdout().flush()?;
            let sizes: Vec<u64> = items.iter().map(|item| item.size_bytes).collect();
            let mut prompter = TerminalPrompter { wording: WORDING };
            match prompt::select(&mut prompter, &sizes, &table.rows)? {
                Selection::Delete(indices) => indices,
                Selection::Cancelled => {
                    println!("Nothing deleted.");
                    return Ok(ExitCode::SUCCESS);
                }
                Selection::Interrupted => return Ok(ExitCode::from(130)),
            }
        }
    };

    let mut outcomes = vec![Outcome::WouldDelete; items.len()];
    let progress = spinner(show_progress, String::new());
    for (done, &index) in selected.iter().enumerate() {
        let item = &items[index];
        progress.set_message(format!(
            "Deleting {}/{}: {}",
            done + 1,
            selected.len(),
            ctx.path(&item.path)
        ));
        outcomes[index] = match hx_mac_clean::delete(&home, &item.path) {
            Ok(()) => Outcome::Deleted,
            Err(err) => {
                progress.suspend(|| {
                    eprintln!("error: cannot delete {}: {err}", ctx.path(&item.path));
                });
                Outcome::Failed(err.to_string())
            }
        };
    }
    progress.finish_and_clear();

    let summary = Summary::new(items, &outcomes, found.fresh_leftovers);
    if mode == Mode::DryRun {
        println!("Dry run: nothing deleted.");
    } else {
        println!(
            "{}",
            render::deleted_line(summary.deleted, summary.deleted_bytes, summary.failed)
        );
    }
    Ok(if summary.failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

/// The kinds to search: those named with `--kind`, else those the config
/// file leaves enabled. In the order of `Kind::ALL`, each once.
fn effective_kinds(named: &[Kind], enabled: Vec<Kind>) -> Vec<Kind> {
    let mut kinds = if named.is_empty() {
        enabled
    } else {
        named.to_vec()
    };
    kinds.sort();
    kinds.dedup();
    kinds
}

/// The notes and warnings that follow the listing, one per line.
fn notes(
    found: &Scan,
    wanted_leftovers: bool,
    app_dirs: &[PathBuf],
    min_age: Duration,
    ctx: &RenderContext,
) -> Vec<String> {
    let mut lines = Vec::new();
    if wanted_leftovers && !found.leftovers_searched {
        let dirs: Vec<String> = app_dirs.iter().map(|dir| ctx.path(dir)).collect();
        lines.push(format!(
            "warning: no apps found in {}; leftovers of uninstalled apps were not searched",
            dirs.join(", ")
        ));
    }
    if found.fresh_leftovers > 0 {
        lines.push(format!(
            "note: held back {}: files of the same vendor changed in the last {} days \
             (--older-than 0d lists them)",
            plural(found.fresh_leftovers, "leftover", "leftovers"),
            min_age.as_secs() / 86_400
        ));
    }
    if !found.warnings.is_empty() {
        lines.push(format!(
            "warning: left out {} that could not be read; \
             on macOS the terminal may need Full Disk Access",
            render::items(found.warnings.len())
        ));
    }
    lines
}

fn print_notes(notes: &[String]) {
    for note in notes {
        eprintln!("{note}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hx_mac_clean::ScanWarning;
    use std::path::Path;

    #[test]
    fn named_kinds_replace_the_enabled_ones() {
        let enabled = vec![Kind::Leftover, Kind::Cache];
        assert_eq!(effective_kinds(&[], enabled.clone()), enabled);
        assert_eq!(
            effective_kinds(&[Kind::Installer, Kind::Log, Kind::Installer], enabled),
            [Kind::Log, Kind::Installer]
        );
        assert!(effective_kinds(&[], Vec::new()).is_empty());
    }

    fn context(home: &Path) -> RenderContext<'_> {
        RenderContext {
            now: SystemTime::now(),
            cwd: None,
            home: Some(home),
        }
    }

    #[test]
    fn a_clean_scan_has_no_notes() {
        let found = Scan {
            leftovers_searched: true,
            ..Default::default()
        };
        let ctx = context(Path::new("/Users/u"));
        let day = Duration::from_secs(86_400);
        assert!(notes(&found, true, &[], 30 * day, &ctx).is_empty());
        // Leftovers were not asked for, so not searching them is no news.
        let found = Scan::default();
        assert!(notes(&found, false, &[], 30 * day, &ctx).is_empty());
    }

    #[test]
    fn notes_text() {
        let found = Scan {
            items: Vec::new(),
            warnings: vec![ScanWarning {
                path: PathBuf::from("/Users/u/Library/Containers"),
                message: "Operation not permitted (os error 1)".into(),
            }],
            fresh_leftovers: 1,
            leftovers_searched: false,
        };
        let app_dirs = [
            PathBuf::from("/Applications"),
            PathBuf::from("/Users/u/Applications"),
        ];
        let ctx = context(Path::new("/Users/u"));
        let lines = notes(
            &found,
            true,
            &app_dirs,
            Duration::from_secs(14 * 86_400),
            &ctx,
        );
        assert_eq!(
            lines,
            [
                "warning: no apps found in /Applications, ~/Applications; \
                 leftovers of uninstalled apps were not searched",
                "note: held back 1 leftover: files of the same vendor changed in the last 14 days \
                 (--older-than 0d lists them)",
                "warning: left out 1 item that could not be read; \
                 on macOS the terminal may need Full Disk Access",
            ]
        );
    }
}
```

**`crates/hx/src/commands/mac_clean/dirs.rs`**, complete file:

<!-- hx:file step=9 path=crates/hx/src/commands/mac_clean/dirs.rs -->
```rust
//! Which directories `hx mac-clean` works on (ADR-0007).

use std::path::{Path, PathBuf};

/// Searched for installed apps on macOS, together with `~/Applications` and
/// the config's `app_dirs`, when `--apps` is not given.
pub const SYSTEM_APP_DIR: &str = "/Applications";

/// What the directories are worked out from.
pub struct DirInputs<'a> {
    pub is_macos: bool,
    /// `--home`
    pub home: Option<&'a Path>,
    /// `--apps`
    pub apps: &'a [PathBuf],
    /// `$HOME`
    pub env_home: Option<PathBuf>,
    /// `app_dirs` from the config file.
    pub config_app_dirs: &'a [PathBuf],
}

#[derive(Debug, PartialEq, Eq)]
pub struct Dirs {
    /// The home directory to scan, as given.
    pub home: PathBuf,
    /// Where installed apps are looked for.
    pub apps: Vec<PathBuf>,
}

/// `Err` is a usage error message.
pub fn resolve(inputs: DirInputs) -> Result<Dirs, &'static str> {
    let home = match (inputs.home, inputs.is_macos) {
        (Some(home), _) => home.to_path_buf(),
        (None, true) => inputs
            .env_home
            .filter(|home| !home.as_os_str().is_empty())
            .ok_or("HOME is not set: pass --home <DIR> and --apps <DIR>")?,
        (None, false) => {
            return Err(
                "hx mac-clean scans a macOS home directory: on this system pass --home <DIR> and --apps <DIR>",
            );
        }
    };
    let apps = if inputs.apps.is_empty() {
        let mut apps = vec![PathBuf::from(SYSTEM_APP_DIR), home.join("Applications")];
        apps.extend(inputs.config_app_dirs.iter().cloned());
        apps
    } else {
        inputs.apps.to_vec()
    };
    Ok(Dirs { home, apps })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(items: &[&str]) -> Vec<PathBuf> {
        items.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn macos_defaults_come_from_the_environment() {
        let extra = paths(&["/Volumes/Data/Applications"]);
        let dirs = resolve(DirInputs {
            is_macos: true,
            home: None,
            apps: &[],
            env_home: Some(PathBuf::from("/Users/u")),
            config_app_dirs: &extra,
        })
        .unwrap();
        assert_eq!(dirs.home, PathBuf::from("/Users/u"));
        assert_eq!(
            dirs.apps,
            paths(&[
                "/Applications",
                "/Users/u/Applications",
                "/Volumes/Data/Applications"
            ])
        );
    }

    #[test]
    fn apps_flag_replaces_every_other_app_directory() {
        let given = paths(&["/a", "/b"]);
        let extra = paths(&["/Volumes/Data/Applications"]);
        for is_macos in [true, false] {
            let dirs = resolve(DirInputs {
                is_macos,
                home: Some(Path::new("/mnt/mac/Users/u")),
                apps: &given,
                env_home: Some(PathBuf::from("/home/me")),
                config_app_dirs: &extra,
            })
            .unwrap();
            assert_eq!(dirs.home, PathBuf::from("/mnt/mac/Users/u"));
            assert_eq!(dirs.apps, given);
        }
    }

    #[test]
    fn other_systems_need_the_home_flag() {
        let given = paths(&["/a"]);
        for apps in [&[][..], &given[..]] {
            let err = resolve(DirInputs {
                is_macos: false,
                home: None,
                apps,
                env_home: Some(PathBuf::from("/home/me")),
                config_app_dirs: &[],
            })
            .unwrap_err();
            assert!(err.contains("pass --home <DIR> and --apps <DIR>"), "{err}");
        }
    }

    #[test]
    fn macos_without_home_variable_is_an_error() {
        for env_home in [None, Some(PathBuf::new())] {
            let err = resolve(DirInputs {
                is_macos: true,
                home: None,
                apps: &[],
                env_home,
                config_app_dirs: &[],
            })
            .unwrap_err();
            assert!(err.starts_with("HOME is not set"), "{err}");
        }
    }
}
```

**`crates/hx/src/commands/mac_clean/render.rs`**, complete file:

<!-- hx:file step=9 path=crates/hx/src/commands/mac_clean/render.rs -->
```rust
//! Text shown by `hx mac-clean`: the table and the summary lines.

use hx_core::human::format_size;
use hx_mac_clean::Item;

use crate::ui::text::{RenderContext, plural};

pub struct Table {
    pub header: String,
    /// One row per item, in the same order.
    pub rows: Vec<String>,
}

pub fn table(items: &[Item], ctx: &RenderContext) -> Table {
    let cells: Vec<[String; 4]> = items
        .iter()
        .map(|item| {
            [
                format_size(item.size_bytes),
                item.kind.name().to_string(),
                ctx.age(item.last_modified),
                ctx.path(&item.path),
            ]
        })
        .collect();
    let width = |column: usize, header: &str| {
        cells
            .iter()
            .map(|row| row[column].chars().count())
            .chain([header.len()])
            .max()
            .unwrap_or(0)
    };
    let kw = width(1, "KIND");
    let mw = width(2, "MODIFIED");
    let line = |size: &str, kind: &str, modified: &str, path: &str| {
        format!("{size:>10}  {kind:<kw$}  {modified:<mw$}  {path}")
    };
    Table {
        header: line("SIZE", "KIND", "MODIFIED", "PATH"),
        rows: cells
            .iter()
            .map(|[size, kind, modified, path]| line(size, kind, modified, path))
            .collect(),
    }
}

pub fn items(count: usize) -> String {
    plural(count, "item", "items")
}

pub fn found_line(count: usize, bytes: u64) -> String {
    format!("Found {} ({}).", items(count), format_size(bytes))
}

pub fn deleted_line(deleted: usize, bytes: u64, failed: usize) -> String {
    let deleted = items(deleted);
    let size = format_size(bytes);
    if failed == 0 {
        format!("Deleted {deleted} ({size}).")
    } else {
        format!("Deleted {deleted} ({size}); {failed} failed.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hx_mac_clean::Kind;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    const DAY: Duration = Duration::from_secs(86_400);

    fn item(path: &str, kind: Kind, size: u64, modified: Option<SystemTime>) -> Item {
        Item {
            path: PathBuf::from(path),
            kind,
            bundle_id: None,
            last_modified: modified,
            size_bytes: size,
        }
    }

    #[test]
    fn table_aligns_columns() {
        let now = SystemTime::now();
        let ctx = RenderContext {
            now,
            cwd: None,
            home: Some(Path::new("/Users/u")),
        };
        let items = [
            item(
                "/Users/u/Library/Developer/Xcode/DerivedData/App-abc",
                Kind::Xcode,
                3 * 1024 * 1024,
                Some(now - 400 * DAY),
            ),
            item(
                "/Users/u/Library/Preferences/com.gone.editor.plist",
                Kind::Leftover,
                4096,
                Some(now - 40 * DAY),
            ),
            item("/Volumes/x/Downloads/a.dmg", Kind::Installer, 512, None),
        ];
        let table = table(&items, &ctx);
        assert_eq!(table.header, "      SIZE  KIND       MODIFIED     PATH");
        assert_eq!(
            table.rows,
            [
                "   3.0 MiB  xcode      1 year ago   ~/Library/Developer/Xcode/DerivedData/App-abc",
                "   4.0 KiB  leftover   1 month ago  ~/Library/Preferences/com.gone.editor.plist",
                "     512 B  installer  unknown      /Volumes/x/Downloads/a.dmg",
            ]
        );
    }

    #[test]
    fn empty_table_has_only_a_header() {
        let ctx = RenderContext {
            now: SystemTime::now(),
            cwd: None,
            home: None,
        };
        let table = table(&[], &ctx);
        assert_eq!(table.header, "      SIZE  KIND  MODIFIED  PATH");
        assert!(table.rows.is_empty());
    }

    #[test]
    fn summary_lines() {
        assert_eq!(found_line(1, 1024), "Found 1 item (1.0 KiB).");
        assert_eq!(found_line(3, 3072), "Found 3 items (3.0 KiB).");
        assert_eq!(deleted_line(1, 512, 0), "Deleted 1 item (512 B).");
        assert_eq!(deleted_line(0, 0, 0), "Deleted 0 items (0 B).");
        assert_eq!(
            deleted_line(2, 2048, 1),
            "Deleted 2 items (2.0 KiB); 1 failed."
        );
    }
}
```

**`crates/hx/src/commands/mac_clean/report.rs`**, complete file:

<!-- hx:file step=9 path=crates/hx/src/commands/mac_clean/report.rs -->
```rust
//! What happened to the listed items.

use hx_mac_clean::Item;

/// What happened to one listed item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    WouldDelete,
    Deleted,
    Failed(String),
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub found: usize,
    pub found_bytes: u64,
    pub deleted: usize,
    pub deleted_bytes: u64,
    pub failed: usize,
    pub fresh_leftovers: usize,
}

impl Summary {
    /// `outcomes[i]` belongs to `items[i]`.
    pub fn new(items: &[Item], outcomes: &[Outcome], fresh_leftovers: usize) -> Self {
        let mut summary = Summary {
            fresh_leftovers,
            ..Default::default()
        };
        for (item, outcome) in items.iter().zip(outcomes) {
            summary.found += 1;
            summary.found_bytes += item.size_bytes;
            match outcome {
                Outcome::WouldDelete => {}
                Outcome::Deleted => {
                    summary.deleted += 1;
                    summary.deleted_bytes += item.size_bytes;
                }
                Outcome::Failed(_) => summary.failed += 1,
            }
        }
        summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hx_mac_clean::Kind;
    use std::path::PathBuf;

    fn item(size: u64) -> Item {
        Item {
            path: PathBuf::from("/Users/u/Library/Caches/x"),
            kind: Kind::Cache,
            bundle_id: None,
            last_modified: None,
            size_bytes: size,
        }
    }

    #[test]
    fn summary_counts_outcomes() {
        let items = [item(300), item(200), item(100)];
        let outcomes = [
            Outcome::Deleted,
            Outcome::Failed("Permission denied".into()),
            Outcome::WouldDelete,
        ];
        assert_eq!(
            Summary::new(&items, &outcomes, 2),
            Summary {
                found: 3,
                found_bytes: 600,
                deleted: 1,
                deleted_bytes: 300,
                failed: 1,
                fresh_leftovers: 2,
            }
        );
        assert_eq!(Summary::new(&[], &[], 0), Summary::default());
    }
}
```

### I.2 Flags, dispatch, config, agent-help tests

Patch for `Cargo.toml`, `crates/hx/Cargo.toml`, `crates/hx/src/cli.rs`, `crates/hx/src/main.rs`, `crates/hx/src/config.rs`, `crates/hx/src/commands/mod.rs`, `crates/hx/src/meta/agents_help.rs`:

<!-- hx:patch step=9 -->
```diff
diff --git a/Cargo.toml b/Cargo.toml
index de28fa8..19222e4 100644
--- a/Cargo.toml
+++ b/Cargo.toml
@@ -26,6 +26,7 @@ serde_json = "1"
 plist = "1.10"
 hx-core = { path = "crates/hx-core" }
 hx-clean = { path = "crates/hx-clean" }
+hx-mac-clean = { path = "crates/hx-mac-clean" }
 tempfile = "3.27"
 assert_cmd = "2.2"
 predicates = "3.1"
diff --git a/crates/hx/Cargo.toml b/crates/hx/Cargo.toml
index 3847c4f..f94dff7 100644
--- a/crates/hx/Cargo.toml
+++ b/crates/hx/Cargo.toml
@@ -13,6 +13,7 @@ anyhow.workspace = true
 clap.workspace = true
 hx-clean.workspace = true
 hx-core.workspace = true
+hx-mac-clean.workspace = true
 indicatif.workspace = true
 inquire.workspace = true
 serde.workspace = true
diff --git a/crates/hx/src/cli.rs b/crates/hx/src/cli.rs
index 467f176..7768289 100644
--- a/crates/hx/src/cli.rs
+++ b/crates/hx/src/cli.rs
@@ -4,6 +4,7 @@ use std::path::PathBuf;
 use std::time::Duration;
 
 use clap::{Args, CommandFactory, Parser, Subcommand};
+use hx_mac_clean::Kind;
 
 #[derive(Debug, Parser)]
 #[command(
@@ -38,6 +39,9 @@ pub struct Cli {
 pub enum Command {
     /// Find and delete regenerable build and dependency directories
     Clean(CleanArgs),
+    /// Find and delete leftovers of uninstalled apps and stale files in a macOS home directory
+    #[command(name = "mac-clean")]
+    MacClean(MacCleanArgs),
 }
 
 #[derive(Debug, Args)]
@@ -77,10 +81,61 @@ pub struct CleanArgs {
     pub hidden: bool,
 }
 
+#[derive(Debug, Args)]
+#[command(after_help = "\
+Examples:
+  hx mac-clean                                  scan your home directory, then ask
+  hx mac-clean --dry-run                        list only, delete nothing
+  hx mac-clean --kind cache,xcode               only stale caches and Xcode files
+  hx mac-clean --kind leftover --older-than 0d  leftovers of apps removed recently
+
+Kinds: leftover (data of apps that are no longer installed), cache, log,
+xcode (build output and device support files), installer (.dmg and .pkg
+files in Downloads). Leftovers are found by a rule of thumb: read the list
+before you confirm. Deletion is permanent.")]
+pub struct MacCleanArgs {
+    /// Only these kinds, separated by commas: leftover, cache, log, xcode, installer [default: all]
+    #[arg(long = "kind", value_name = "KIND", value_delimiter = ',', value_parser = parse_kind_arg)]
+    pub kinds: Vec<Kind>,
+
+    /// Only items not modified for at least AGE: a number and d, w, m or y (30d, 8w, 6m, 1y)
+    #[arg(long, value_name = "AGE", default_value = "30d", value_parser = parse_age_arg)]
+    pub older_than: Duration,
+
+    /// Smallest cache, log, Xcode or installer item to list: bytes, or a number and K, M or G
+    #[arg(long, value_name = "SIZE", default_value = "1M", value_parser = parse_size_arg)]
+    pub min_size: u64,
+
+    /// Scan DIR instead of your home directory (needs --apps)
+    #[arg(long, value_name = "DIR", requires = "apps")]
+    pub home: Option<PathBuf>,
+
+    /// Look for installed apps in DIR instead of /Applications and ~/Applications (repeatable)
+    #[arg(long, value_name = "DIR")]
+    pub apps: Vec<PathBuf>,
+
+    /// List what would be deleted and delete nothing
+    #[arg(short = 'n', long, conflicts_with = "yes")]
+    pub dry_run: bool,
+
+    /// Delete everything listed without asking
+    #[arg(short = 'y', long)]
+    pub yes: bool,
+}
+
 fn parse_age_arg(text: &str) -> Result<Duration, String> {
     hx_core::human::parse_age(text).map_err(|err| err.to_string())
 }
 
+fn parse_size_arg(text: &str) -> Result<u64, String> {
+    hx_core::human::parse_size(text).map_err(|err| err.to_string())
+}
+
+fn parse_kind_arg(text: &str) -> Result<Kind, String> {
+    Kind::from_name(text)
+        .ok_or_else(|| format!("unknown kind \"{text}\": expected one of {}", Kind::names()))
+}
+
 /// Reports an invalid combination of arguments the way clap does and exits
 /// with code 2.
 pub fn usage_error(message: &str) -> ! {
diff --git a/crates/hx/src/commands/mod.rs b/crates/hx/src/commands/mod.rs
index 1e544bd..919afca 100644
--- a/crates/hx/src/commands/mod.rs
+++ b/crates/hx/src/commands/mod.rs
@@ -2,3 +2,4 @@
 //! to its domain crate, and owns the command's terminal output.
 
 pub mod clean;
+pub mod mac_clean;
diff --git a/crates/hx/src/config.rs b/crates/hx/src/config.rs
index 9934f8a..6ddc94b 100644
--- a/crates/hx/src/config.rs
+++ b/crates/hx/src/config.rs
@@ -8,6 +8,8 @@ use std::path::Path;
 pub struct Config {
     #[serde(default)]
     pub clean: hx_clean::CleanConfig,
+    #[serde(default, rename = "mac-clean")]
+    pub mac_clean: hx_mac_clean::MacCleanConfig,
 }
 
 /// Loads the config from `explicit`, or from the default location.
diff --git a/crates/hx/src/main.rs b/crates/hx/src/main.rs
index 0d011a8..d762bb3 100644
--- a/crates/hx/src/main.rs
+++ b/crates/hx/src/main.rs
@@ -25,6 +25,7 @@ fn run(cli: Cli) -> anyhow::Result<ExitCode> {
     if cli.agents_help {
         let topic = match cli.command {
             Some(Command::Clean(_)) => Topic::Clean,
+            Some(Command::MacClean(_)) => Topic::MacClean,
             None => Topic::Overview,
         };
         print!("{}", meta::agents_help::render(topic));
@@ -50,5 +51,6 @@ fn run(cli: Cli) -> anyhow::Result<ExitCode> {
     let config = config::load(cli.config.as_deref())?;
     match command {
         Command::Clean(args) => commands::clean::run(&args, &config),
+        Command::MacClean(args) => commands::mac_clean::run(&args, &config),
     }
 }
diff --git a/crates/hx/src/meta/agents_help.rs b/crates/hx/src/meta/agents_help.rs
index ee021a5..ff6bb7c 100644
--- a/crates/hx/src/meta/agents_help.rs
+++ b/crates/hx/src/meta/agents_help.rs
@@ -2,18 +2,21 @@
 
 const OVERVIEW: &str = include_str!("../../agents-help/overview.md");
 const CLEAN: &str = include_str!("../../agents-help/clean.md");
+const MAC_CLEAN: &str = include_str!("../../agents-help/mac-clean.md");
 
 /// Which part of the reference to print.
 pub enum Topic {
     /// The overview followed by every command section.
     Overview,
     Clean,
+    MacClean,
 }
 
 pub fn render(topic: Topic) -> String {
     match topic {
-        Topic::Overview => format!("{OVERVIEW}\n{CLEAN}"),
+        Topic::Overview => format!("{OVERVIEW}\n{CLEAN}\n{MAC_CLEAN}"),
         Topic::Clean => CLEAN.to_string(),
+        Topic::MacClean => MAC_CLEAN.to_string(),
     }
 }
 
@@ -69,10 +72,50 @@ mod tests {
         }
     }
 
+    #[test]
+    fn mac_clean_section_documents_every_flag() {
+        let cli = Cli::command();
+        let mac_clean = cli.find_subcommand("mac-clean").unwrap();
+        for flag in long_flags(mac_clean) {
+            assert!(
+                MAC_CLEAN.contains(&flag),
+                "mac-clean.md does not mention {flag}"
+            );
+        }
+    }
+
+    #[test]
+    fn mac_clean_section_lists_every_kind_and_location() {
+        for kind in hx_mac_clean::Kind::ALL {
+            let name = format!("`{}`", kind.name());
+            assert!(
+                MAC_CLEAN.contains(&name),
+                "mac-clean.md does not list kind {name}"
+            );
+        }
+        let leftover = hx_mac_clean::LEFTOVER_LOCATIONS.iter().map(|l| l.dir);
+        let stale = hx_mac_clean::STALE_LOCATIONS.iter().map(|l| l.dir);
+        for dir in leftover.chain(stale) {
+            let path = format!("`~/{dir}`");
+            assert!(
+                MAC_CLEAN.contains(&path),
+                "mac-clean.md does not list location {path}"
+            );
+        }
+        for prefix in hx_mac_clean::PROTECTED_PREFIXES {
+            let name = format!("`{prefix}`");
+            assert!(
+                MAC_CLEAN.contains(&name),
+                "mac-clean.md does not list protected prefix {name}"
+            );
+        }
+    }
+
     #[test]
     fn overview_topic_includes_every_section() {
         let text = render(Topic::Overview);
         assert!(text.starts_with("# hx agent reference"));
         assert!(text.contains("\n## hx clean\n"));
+        assert!(text.contains("\n## hx mac-clean\n"));
     }
 }
```

### I.3 Agent reference

**`crates/hx/agents-help/mac-clean.md`**, complete file:

<!-- hx:file step=9 path=crates/hx/agents-help/mac-clean.md -->
````markdown
## hx mac-clean

Looks through a macOS home directory for two things: leftovers of apps that
are no longer installed, and disposable files that nothing has modified for a
while (caches, logs, Xcode build output, installers in Downloads). It reports
each one's size and age and deletes the confirmed ones. Deletion is
permanent; there is no trash and no undo.

### Synopsis

```
hx mac-clean [--kind <KIND>[,<KIND>]...] [--older-than <AGE>] [--min-size <SIZE>]
             [--home <DIR> --apps <DIR>...] [--dry-run | --yes]
```

### Arguments and flags

| Flag | Effect |
|------|--------|
| `--kind <KIND>` | Search only these kinds. Separate several with commas or repeat the flag. Default: every kind that the config file does not turn off. A kind named here is searched even when the config file turns it off. |
| `--older-than <AGE>` | List only what has not been modified for at least AGE. Default: `30d`. AGE is a whole number and a unit: `d` days, `w` weeks, `m` months (30 days), `y` years (365 days). `0d` removes the age limit. Note that `m` is months, not minutes. |
| `--min-size <SIZE>` | Smallest `cache`, `log`, `xcode` or `installer` item to list. Default: `1M`. SIZE is a whole number of bytes, or a whole number followed by `K`, `M` or `G` (KiB, MiB, GiB). `0` lists every size. Leftovers are listed whatever their size. |
| `--home <DIR>` | Scan DIR as the home directory instead of `$HOME`. Requires `--apps`. |
| `--apps <DIR>` | Search DIR for installed apps. Repeatable. When given, only these directories are searched; `/Applications`, `~/Applications` and the config file's `app_dirs` are not. Each DIR must exist. |
| `--dry-run`, `-n` | List what would be deleted. Deletes nothing. |
| `--yes`, `-y` | Delete everything listed, without asking. Cannot be combined with `--dry-run`. |

Outside a terminal, one of `--dry-run` or `--yes` is required. Without it the
command exits with code 2 and deletes nothing.

On macOS the command works on `$HOME`. On any other system it exits with
code 2 unless `--home` and `--apps` are given; that is meant for a macOS home
directory mounted from another machine.

### Workflow for agents

1. List: `hx mac-clean --dry-run`
2. Read the listing. Narrow it with `--kind`, `--older-than` and `--min-size`
   until it contains only what should go. There is no flag for choosing
   single items; to keep one, add its name to `ignore` in the config file.
3. Delete: run the same command with `--yes` in place of `--dry-run`.

Do not run `hx mac-clean --yes` unless the user asked you to clean their Mac.
Leftovers are found by a heuristic and deleting them cannot be undone: when
the listing contains any, show it to the user and get their agreement before
you delete. `--kind cache,log,xcode,installer` leaves leftovers out.

### Kinds

| Kind | What | Where |
|------|------|-------|
| `leftover` | Data of an app that is no longer installed | The directories under "Leftovers" below |
| `cache` | Entries of the cache directory | `~/Library/Caches` |
| `log` | Entries of the log directory | `~/Library/Logs` |
| `xcode` | Build output, device support files, simulator caches | `~/Library/Developer/Xcode/DerivedData`, `~/Library/Developer/Xcode/iOS DeviceSupport`, `~/Library/Developer/Xcode/watchOS DeviceSupport`, `~/Library/Developer/Xcode/tvOS DeviceSupport`, `~/Library/Developer/CoreSimulator/Caches` |
| `installer` | `.dmg` and `.pkg` files | `~/Downloads`, not its subdirectories |

An item is one entry directly inside one of these directories: a file, or a
directory together with everything in it.

### Stale items

An entry is listed as `cache`, `log`, `xcode` or `installer` when both hold:

1. Nothing in it was modified for at least `--older-than`. What counts is the
   newest modification time of the entry and of every file and directory
   inside it.
2. Its disk usage is at least `--min-size`.

### Leftovers

An entry is listed as `leftover` when all of these hold:

1. Its name is a bundle identifier: three or more labels separated by dots,
   such as `com.example.Editor`, followed by the suffix its directory uses.

   | Directory | Entry name | Proves an app |
   |-----------|------------|---------------|
   | `~/Library/Preferences` | `<id>.plist` | yes |
   | `~/Library/Saved Application State` | `<id>.savedState` | yes |
   | `~/Library/Containers` | `<id>` | yes |
   | `~/Library/Application Scripts` | `<id>` | yes |
   | `~/Library/Application Support` | `<id>` | no |
   | `~/Library/Caches` | `<id>` | no |
   | `~/Library/Logs` | `<id>` | no |
   | `~/Library/HTTPStorages` | `<id>` or `<id>.binarycookies` | no |
   | `~/Library/WebKit` | `<id>` | no |

2. No installed app has an identifier with the same first two labels (the
   vendor, here `com.example`). One installed app of a vendor protects
   everything of that vendor. Installed apps are the `.app` bundles up to
   four levels deep in `/Applications`, `~/Applications` and the config
   file's `app_dirs`, and the helper apps, extensions and XPC services
   nested in them.
3. The same identifier has an entry in a directory marked "proves an app".
   Data that only a command-line tool wrote, for example
   `~/Library/Application Support/io.example.tool` with no preferences file,
   is never a leftover.
4. Nothing that carries an identifier of that vendor was modified for at
   least `--older-than`. One recent change holds back every leftover of the
   vendor. The number held back is printed in a note on stderr.

Data stored under an app's display name (`~/Library/Application Support/Editor`)
is not recognised and stays.

When no app at all is found in the app directories, leftovers are not
searched and a warning says so. An empty list of installed apps would make
everything look uninstalled. When one of the directories in the table exists
but cannot be read, no leftover is listed either, because what is known
about each vendor is then incomplete.

An app that is installed outside the app directories and has not been used
for longer than `--older-than` looks uninstalled. Add its directory to
`app_dirs`, or its identifier to `ignore`, in the config file.

### Never listed

- Symlinks, and entries whose name starts with a dot.
- Entries whose name starts with `com.apple.`, `org.cups.`, `org.python.`,
  `net.java.` or `com.oracle.`. They belong to macOS or to runtimes that have
  no app bundle.
- Names in `ignore` in the config file.
- Entries that could not be read completely. They are counted in a warning.
  On macOS the terminal may need Full Disk Access to read all of `~/Library`.

### Deletion

Each confirmed item is removed for good: a file is unlinked, a directory is
removed with everything in it. Symlinks inside a directory are removed, not
followed. Immediately before deleting, the path is checked again: it must be
an entry directly inside one of the directories above, must not have a
protected or hidden name, and must not be a symlink.

If deleting one item fails, the error is printed, the remaining items are
still deleted, and the exit code is 1. A directory whose deletion failed can
be partly gone. On macOS, deleting from `~/Library/Containers` can require
Full Disk Access for the terminal.

### Output

The table has the columns `SIZE`, `KIND`, `MODIFIED` and `PATH`, largest item
first. `MODIFIED` is the newest modification time inside the item; for a
leftover it is the newest one among everything of the same vendor. Paths are
shown relative to the scanned home directory, as `~/...`. Sizes are disk
usage, not apparent file size.

### Configuration

In the hx config file:

```toml
[mac-clean]
disable = ["installer"]                      # kinds that are not searched
ignore = ["com.example.tool", "Homebrew"]    # entry names that are never listed
app_dirs = ["/Volumes/Data/Applications"]    # more directories with installed apps
```

An `ignore` entry matches an entry with exactly that name, or with that name
followed by a dot and anything: `com.example.tool` also covers
`com.example.tool.plist` and `com.example.tool.helper`. Letter case does not
matter. `app_dirs` entries must be absolute paths. Unknown keys and unknown
kinds in `disable` are errors.
````

Patch for `crates/hx/agents-help/overview.md`, `CHANGELOG.md`:

<!-- hx:patch step=9 -->
```diff
diff --git a/CHANGELOG.md b/CHANGELOG.md
index 4e61083..32c2718 100644
--- a/CHANGELOG.md
+++ b/CHANGELOG.md
@@ -6,6 +6,27 @@ All notable changes to hx are documented in this file. The format follows
 
 ## [Unreleased]
 
+### Added
+
+- `hx mac-clean` looks through a macOS home directory for leftovers of apps
+  that are no longer installed and for caches, logs, Xcode build output and
+  installers in Downloads that nothing has modified for a while. It shows
+  each one's size and age and deletes the ones you confirm.
+- An app counts as uninstalled when no app in `/Applications` or
+  `~/Applications` shares the first two labels of its bundle identifier.
+  Its files are offered once none of them has changed for 30 days.
+- Deletion is permanent, as in `hx clean`. Symlinks are never followed, and
+  files of macOS itself (`com.apple.*`) are never offered.
+- `--kind` limits the search to some kinds. `--older-than <AGE>` (default
+  `30d`) and `--min-size <SIZE>` (default `1M`) set what is old enough and
+  large enough to list.
+- `--dry-run` lists without deleting; `--yes` deletes without asking.
+- `--home <DIR>` and `--apps <DIR>` point the command at another home
+  directory and other app directories. Systems other than macOS require
+  them.
+- A `[mac-clean]` config section can turn kinds off, name entries that are
+  never listed, and add directories with installed apps.
+
 ## [0.1.0] - 2026-11-30
 
 ### Added
diff --git a/crates/hx/agents-help/overview.md b/crates/hx/agents-help/overview.md
index 076f6c1..17307da 100644
--- a/crates/hx/agents-help/overview.md
+++ b/crates/hx/agents-help/overview.md
@@ -39,3 +39,4 @@ the machine-oriented reference; `hx --help` is the version for people.
 | Command | Purpose |
 |---------|---------|
 | `hx clean` | Find and delete regenerable build and dependency directories. |
+| `hx mac-clean` | Find and delete leftovers of uninstalled apps and stale caches, logs, Xcode files and installers in a macOS home directory. |
```

### I.4 End-to-end tests

**`crates/hx/tests/mac_clean.rs`**, complete file:

<!-- hx:file step=9 path=crates/hx/tests/mac_clean.rs -->
```rust
//! End-to-end tests of `hx mac-clean`. Every run works on a home directory
//! built inside a fresh temporary directory, named with `--home`, and never
//! on the real one: the command deletes permanently.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use predicates::prelude::*;
use tempfile::TempDir;

const MIB: usize = 1 << 20;

/// Runs hx with an empty config home so the developer's own config never
/// leaks into a test.
struct Hx {
    config_home: TempDir,
}

impl Hx {
    fn new() -> Self {
        Self {
            config_home: tempfile::tempdir().unwrap(),
        }
    }

    fn cmd(&self) -> assert_cmd::Command {
        let mut cmd = assert_cmd::Command::cargo_bin("hx").unwrap();
        cmd.env("XDG_CONFIG_HOME", self.config_home.path())
            .env_remove("HX_CONFIG");
        cmd
    }

    /// `hx mac-clean --home <home> --apps <apps> <args>`
    fn mac_clean(&self, fixture: &Fixture, args: &[&str]) -> assert_cmd::Command {
        let mut cmd = self.cmd();
        cmd.arg("mac-clean")
            .arg("--home")
            .arg(fixture.home())
            .arg("--apps")
            .arg(fixture.apps())
            .args(args);
        cmd
    }
}

/// A temporary directory holding `home` and `apps`.
struct Fixture {
    tmp: TempDir,
}

impl Fixture {
    fn home(&self) -> PathBuf {
        self.tmp.path().join("home")
    }

    fn apps(&self) -> PathBuf {
        self.tmp.path().join("apps")
    }

    fn library(&self) -> PathBuf {
        self.home().join("Library")
    }
}

fn write(path: &Path, bytes: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![7u8; bytes]).unwrap();
}

/// Sets the modification time of `path` and of everything below it to `days`
/// days ago. Call it after the tree is complete: creating an entry in a
/// directory makes that directory look modified again.
fn age_tree(path: &Path, days: u64) {
    if path.is_dir() {
        for entry in fs::read_dir(path).unwrap() {
            age_tree(&entry.unwrap().path(), days);
        }
    }
    let time = SystemTime::now() - Duration::from_secs(days * 86_400);
    fs::File::open(path).unwrap().set_modified(time).unwrap();
}

fn write_app(apps: &Path, name: &str, id: &str) {
    let info = apps.join(name).join("Contents/Info.plist");
    fs::create_dir_all(info.parent().unwrap()).unwrap();
    let text = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <plist version=\"1.0\">\n<dict>\n\
         \t<key>CFBundleIdentifier</key>\n\t<string>{id}</string>\n\
         </dict>\n</plist>\n"
    );
    fs::write(info, text).unwrap();
}

/// What `hx mac-clean` lists in the fixture with default flags, relative to
/// the home directory.
const LISTED: [&str; 7] = [
    "Library/Preferences/com.gone.editor.plist",
    "Library/Saved Application State/com.gone.editor.savedState",
    "Library/Application Support/com.gone.editor",
    "Library/Caches/com.kept.player",
    "Library/Logs/OldApp",
    "Library/Developer/Xcode/DerivedData/Proj-abc",
    "Downloads/Editor-1.0.dmg",
];

/// What must stay whatever the flags.
const KEPT: [&str; 5] = [
    "Library/Preferences/com.kept.player.plist",
    "Library/Application Support/com.kept.player/library.db",
    "Library/Application Support/io.tool.cli/config.toml",
    "Library/Caches/com.apple.Safari/blob",
    "Downloads/notes.txt",
];

/// One uninstalled app (`com.gone.editor`), one installed app
/// (`com.kept.player`), a tool without an app (`io.tool.cli`), and stale
/// files of every kind, all 400 days old. One cache is fresh and one is
/// small.
fn fixture() -> Fixture {
    let fixture = Fixture {
        tmp: tempfile::tempdir().unwrap(),
    };
    let home = fixture.home();
    let lib = fixture.library();
    write(&lib.join("Preferences/com.gone.editor.plist"), 100);
    write(&lib.join("Preferences/com.kept.player.plist"), 100);
    write(
        &lib.join("Saved Application State/com.gone.editor.savedState/windows.plist"),
        100,
    );
    write(
        &lib.join("Application Support/com.gone.editor/data.db"),
        64 * 1024,
    );
    write(
        &lib.join("Application Support/com.kept.player/library.db"),
        100,
    );
    write(
        &lib.join("Application Support/io.tool.cli/config.toml"),
        100,
    );
    write(&lib.join("Caches/com.kept.player/blob"), 2 * MIB);
    write(&lib.join("Caches/com.apple.Safari/blob"), 2 * MIB);
    write(&lib.join("Caches/tiny/blob"), 100);
    write(&lib.join("Logs/OldApp/app.log"), 2 * MIB);
    write(
        &lib.join("Developer/Xcode/DerivedData/Proj-abc/build.o"),
        3 * MIB,
    );
    write(&home.join("Downloads/Editor-1.0.dmg"), 2 * MIB);
    write(&home.join("Downloads/notes.txt"), 2 * MIB);
    age_tree(&home, 400);
    // Created after the ageing, so it is fresh.
    write(&lib.join("Caches/fresh-tool/blob"), 2 * MIB);

    write_app(&fixture.apps(), "Player.app", "com.kept.player");
    fixture
}

fn stdout_of(cmd: &mut assert_cmd::Command) -> String {
    let output = cmd.assert().success().get_output().stdout.clone();
    String::from_utf8(output).unwrap()
}

fn assert_all_in_place(fixture: &Fixture) {
    for path in LISTED.iter().chain(&KEPT) {
        assert!(fixture.home().join(path).exists(), "{path} is gone");
    }
}

#[test]
fn dry_run_lists_items_and_deletes_nothing() {
    let hx = Hx::new();
    let fixture = fixture();
    let out = stdout_of(&mut hx.mac_clean(&fixture, &["--dry-run"]));
    for path in LISTED {
        assert!(out.contains(path), "missing {path:?} in:\n{out}");
    }
    for expected in [
        "SIZE",
        "leftover",
        "cache",
        "log",
        "xcode",
        "installer",
        "Found 7 items",
        "Dry run: nothing deleted.",
    ] {
        assert!(out.contains(expected), "missing {expected:?} in:\n{out}");
    }
    for absent in [
        "io.tool.cli",
        "fresh-tool",
        "tiny",
        "com.apple",
        "notes.txt",
    ] {
        assert!(!out.contains(absent), "unexpected {absent:?} in:\n{out}");
    }
    assert_all_in_place(&fixture);
}

#[test]
fn yes_deletes_listed_items_and_nothing_else() {
    let hx = Hx::new();
    let fixture = fixture();
    let assert = hx.mac_clean(&fixture, &["--yes"]).assert().success();
    let output = assert.get_output();
    let out = String::from_utf8_lossy(&output.stdout);
    assert!(out.contains("Deleted 7 items"), "{out}");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");

    for path in LISTED {
        assert!(!fixture.home().join(path).exists(), "{path} still exists");
    }
    for path in KEPT {
        assert!(fixture.home().join(path).exists(), "{path} is gone");
    }
    assert!(fixture.library().join("Caches/fresh-tool/blob").exists());
    assert!(fixture.library().join("Caches/tiny/blob").exists());
    // The directories the items were in stay, and nothing is put aside.
    for dir in [
        "Library/Preferences",
        "Library/Saved Application State",
        "Library/Application Support",
        "Library/Caches",
        "Library/Logs",
        "Library/Developer/Xcode/DerivedData",
        "Downloads",
    ] {
        assert!(fixture.home().join(dir).is_dir(), "{dir} is gone");
    }
    assert!(!fixture.home().join(".Trash").exists());
}

#[test]
fn kind_limits_the_listing() {
    let hx = Hx::new();
    let fixture = fixture();
    let out = stdout_of(&mut hx.mac_clean(&fixture, &["--kind", "log,installer", "--dry-run"]));
    assert!(out.contains("Found 2 items"), "{out}");
    assert!(out.contains("OldApp"), "{out}");
    assert!(out.contains("Editor-1.0.dmg"), "{out}");

    let out = stdout_of(&mut hx.mac_clean(
        &fixture,
        &["--kind", "leftover", "--kind", "xcode", "--dry-run"],
    ));
    assert!(out.contains("Found 4 items"), "{out}");
    assert!(!out.contains("OldApp"), "{out}");
}

#[test]
fn unknown_kind_is_usage_error() {
    let hx = Hx::new();
    let fixture = fixture();
    hx.mac_clean(&fixture, &["--kind", "caches", "--dry-run"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("unknown kind \"caches\""));
}

#[test]
fn older_than_and_min_size_widen_the_listing() {
    let hx = Hx::new();
    let fixture = fixture();
    let out = stdout_of(&mut hx.mac_clean(
        &fixture,
        &["--older-than", "0d", "--min-size", "0", "--dry-run"],
    ));
    assert!(out.contains("Found 9 items"), "{out}");
    assert!(out.contains("fresh-tool"), "{out}");
    assert!(out.contains("tiny"), "{out}");

    let out = stdout_of(&mut hx.mac_clean(&fixture, &["--min-size", "3M", "--dry-run"]));
    // The three leftovers, whatever their size, and the 3 MiB Xcode item.
    assert!(out.contains("Found 4 items"), "{out}");
}

#[test]
fn invalid_size_and_age_are_usage_errors() {
    let hx = Hx::new();
    let fixture = fixture();
    hx.mac_clean(&fixture, &["--min-size", "1k", "--dry-run"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("invalid size"));
    hx.mac_clean(&fixture, &["--older-than", "6x", "--dry-run"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("invalid age"));
}

#[test]
fn without_terminal_requires_a_mode_flag() {
    let hx = Hx::new();
    let fixture = fixture();
    hx.mac_clean(&fixture, &[])
        .assert()
        .code(2)
        .stderr(predicate::str::contains(
            "not running in a terminal: pass --dry-run to list or --yes to delete without asking",
        ));
    assert_all_in_place(&fixture);
}

#[test]
fn dry_run_conflicts_with_yes() {
    let hx = Hx::new();
    let fixture = fixture();
    hx.mac_clean(&fixture, &["--dry-run", "--yes"])
        .assert()
        .code(2);
    assert_all_in_place(&fixture);
}

#[test]
fn home_requires_apps() {
    let hx = Hx::new();
    let fixture = fixture();
    hx.cmd()
        .arg("mac-clean")
        .arg("--home")
        .arg(fixture.home())
        .arg("--dry-run")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("--apps"));
}

// On macOS this would scan the real home directory.
#[cfg(not(target_os = "macos"))]
#[test]
fn other_systems_need_the_home_flag() {
    let hx = Hx::new();
    hx.cmd()
        .args(["mac-clean", "--dry-run"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains(
            "pass --home <DIR> and --apps <DIR>",
        ));
}

#[test]
fn missing_home_fails() {
    let hx = Hx::new();
    let fixture = fixture();
    hx.cmd()
        .arg("mac-clean")
        .arg("--home")
        .arg(fixture.tmp.path().join("missing"))
        .arg("--apps")
        .arg(fixture.apps())
        .arg("--dry-run")
        .assert()
        .code(1)
        .stderr(predicate::str::contains("cannot scan"));
}

#[test]
fn home_without_library_fails() {
    let hx = Hx::new();
    let fixture = fixture();
    hx.cmd()
        .arg("mac-clean")
        .arg("--home")
        .arg(fixture.apps())
        .arg("--apps")
        .arg(fixture.apps())
        .arg("--dry-run")
        .assert()
        .code(1)
        .stderr(predicate::str::contains("it has no Library directory"));
}

#[test]
fn missing_apps_directory_fails() {
    let hx = Hx::new();
    let fixture = fixture();
    hx.cmd()
        .arg("mac-clean")
        .arg("--home")
        .arg(fixture.home())
        .arg("--apps")
        .arg(fixture.tmp.path().join("missing"))
        .arg("--yes")
        .assert()
        .code(1)
        .stderr(predicate::str::contains("cannot read app directory"));
    assert_all_in_place(&fixture);
}

#[test]
fn without_installed_apps_leftovers_are_not_searched() {
    let hx = Hx::new();
    let fixture = fixture();
    let empty = fixture.tmp.path().join("no-apps");
    fs::create_dir(&empty).unwrap();
    let assert = hx
        .cmd()
        .arg("mac-clean")
        .arg("--home")
        .arg(fixture.home())
        .arg("--apps")
        .arg(&empty)
        .arg("--dry-run")
        .assert()
        .success();
    let output = assert.get_output();
    let out = String::from_utf8_lossy(&output.stdout);
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(out.contains("Found 4 items"), "{out}");
    assert!(!out.contains("leftover"), "{out}");
    assert!(err.contains("warning: no apps found in"), "{err}");
    assert!(
        err.contains("leftovers of uninstalled apps were not searched"),
        "{err}"
    );
}

#[test]
fn recent_activity_holds_back_leftovers() {
    let hx = Hx::new();
    let fixture = fixture();
    // Something else of the vendor `com.gone` was written just now.
    write(&fixture.library().join("Caches/com.gone.helper/blob"), 100);
    let assert = hx.mac_clean(&fixture, &["--dry-run"]).assert().success();
    let output = assert.get_output();
    let out = String::from_utf8_lossy(&output.stdout);
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(out.contains("Found 4 items"), "{out}");
    assert!(!out.contains("leftover"), "{out}");
    assert!(
        err.contains(
            "note: held back 3 leftovers: files of the same vendor changed in the last 30 days"
        ),
        "{err}"
    );
}

#[test]
fn empty_home_reports_nothing_to_clean() {
    let hx = Hx::new();
    let fixture = Fixture {
        tmp: tempfile::tempdir().unwrap(),
    };
    fs::create_dir_all(fixture.library()).unwrap();
    write_app(&fixture.apps(), "Player.app", "com.kept.player");
    hx.mac_clean(&fixture, &["--dry-run"])
        .assert()
        .success()
        .stdout("Nothing to clean.\n")
        .stderr("");
    hx.mac_clean(&fixture, &["--yes"])
        .assert()
        .success()
        .stdout("Nothing to clean.\n");
}

#[test]
fn config_disables_kinds_and_ignores_names() {
    let hx = Hx::new();
    let fixture = fixture();
    let config = fixture.tmp.path().join("config.toml");
    fs::write(
        &config,
        "[mac-clean]\ndisable = [\"installer\"]\nignore = [\"com.gone.editor\", \"oldapp\"]\n",
    )
    .unwrap();
    let out = stdout_of(
        hx.mac_clean(&fixture, &["--dry-run"])
            .env("HX_CONFIG", &config),
    );
    assert!(out.contains("Found 2 items"), "{out}");
    assert!(out.contains("com.kept.player"), "{out}");
    assert!(out.contains("Proj-abc"), "{out}");

    // Naming a kind searches it even though the config turns it off.
    let out = stdout_of(
        hx.mac_clean(&fixture, &["--kind", "installer", "--dry-run"])
            .env("HX_CONFIG", &config),
    );
    assert!(out.contains("Found 1 item "), "{out}");
    assert!(out.contains("Editor-1.0.dmg"), "{out}");
}

#[test]
fn invalid_config_fails() {
    let hx = Hx::new();
    let fixture = fixture();
    let config = fixture.tmp.path().join("config.toml");
    fs::write(&config, "[mac-clean]\ndisable = [\"caches\"]\n").unwrap();
    hx.mac_clean(&fixture, &["--yes"])
        .env("HX_CONFIG", &config)
        .assert()
        .code(1)
        .stderr(predicate::str::contains("unknown kind \"caches\""));
    assert_all_in_place(&fixture);

    fs::write(&config, "[mac-clean]\ncolour = true\n").unwrap();
    hx.mac_clean(&fixture, &["--dry-run"])
        .env("HX_CONFIG", &config)
        .assert()
        .code(1)
        .stderr(predicate::str::contains("invalid config file"));
}

#[test]
fn mac_clean_agents_help_prints_only_its_section() {
    let hx = Hx::new();
    hx.cmd()
        .args(["mac-clean", "--agents-help"])
        .assert()
        .success()
        .stdout(predicate::str::starts_with("## hx mac-clean"));
    hx.cmd().arg("--agents-help").assert().success().stdout(
        predicate::str::contains("## hx clean").and(predicate::str::contains("## hx mac-clean")),
    );
}

/// Makes `dir` read-only so its entries cannot be removed, runs `f`, then
/// restores the permissions so the temp dir can be cleaned up. Returns false
/// when permissions are not enforced (running as root).
#[cfg(unix)]
fn with_read_only(dir: &Path, f: impl FnOnce()) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o555)).unwrap();
    let enforced = fs::write(dir.join("probe"), b"").is_err();
    if enforced {
        f();
    }
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).unwrap();
    enforced
}

#[cfg(unix)]
#[test]
fn failed_deletion_is_reported_and_exits_1() {
    let hx = Hx::new();
    let fixture = fixture();
    // A read-only item: the file inside it cannot be removed.
    let old_app = fixture.library().join("Logs/OldApp");
    let ran = with_read_only(&old_app, || {
        let assert = hx.mac_clean(&fixture, &["--yes"]).assert().code(1);
        let output = assert.get_output();
        let out = String::from_utf8_lossy(&output.stdout);
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(out.contains("Deleted 6 items"), "{out}");
        assert!(out.contains("; 1 failed."), "{out}");
        assert!(err.contains("error: cannot delete"), "{err}");
        assert!(err.contains("OldApp"), "{err}");
        // The reason is printed once.
        assert_eq!(err.matches("(os error").count(), 1, "{err}");
    });
    if !ran {
        eprintln!("permissions not enforced; skipping");
        return;
    }
    assert!(old_app.join("app.log").exists());
    assert!(
        !fixture
            .library()
            .join("Preferences/com.gone.editor.plist")
            .exists()
    );
}
```

## Appendix J. Step 10: `--json`

### J.1 The report

**`crates/hx/src/commands/mac_clean/report.rs`**, complete file:

<!-- hx:file step=10 path=crates/hx/src/commands/mac_clean/report.rs -->
```rust
//! What happened to the listed items, and the `--json` report of
//! `hx mac-clean` (plan US-02, section 4.7, schema version 1).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use hx_mac_clean::{Item, Kind, ScanWarning};
use serde::Serialize;

/// What happened to one listed item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    WouldDelete,
    Deleted,
    Failed(String),
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub found: usize,
    pub found_bytes: u64,
    pub deleted: usize,
    pub deleted_bytes: u64,
    pub failed: usize,
    pub fresh_leftovers: usize,
}

impl Summary {
    /// `outcomes[i]` belongs to `items[i]`.
    pub fn new(items: &[Item], outcomes: &[Outcome], fresh_leftovers: usize) -> Self {
        let mut summary = Summary {
            fresh_leftovers,
            ..Default::default()
        };
        for (item, outcome) in items.iter().zip(outcomes) {
            summary.found += 1;
            summary.found_bytes += item.size_bytes;
            match outcome {
                Outcome::WouldDelete => {}
                Outcome::Deleted => {
                    summary.deleted += 1;
                    summary.deleted_bytes += item.size_bytes;
                }
                Outcome::Failed(_) => summary.failed += 1,
            }
        }
        summary
    }
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema_version: u32,
    pub dry_run: bool,
    pub home: String,
    pub app_dirs: Vec<String>,
    pub apps_found: usize,
    pub kinds: Vec<&'static str>,
    pub leftovers_searched: bool,
    pub items: Vec<ItemEntry>,
    pub warnings: Vec<WarningEntry>,
    pub summary: Summary,
}

#[derive(Debug, Serialize)]
pub struct ItemEntry {
    pub path: String,
    pub kind: &'static str,
    pub bundle_id: Option<String>,
    pub size_bytes: u64,
    pub last_modified_unix: Option<u64>,
    pub age_days: Option<u64>,
    pub status: Status,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    WouldDelete,
    Deleted,
    Failed,
}

#[derive(Debug, Serialize)]
pub struct WarningEntry {
    pub path: String,
    pub message: String,
}

/// Everything the report is built from.
pub struct ReportInput<'a> {
    pub dry_run: bool,
    pub home: &'a Path,
    pub app_dirs: &'a [PathBuf],
    pub apps_found: usize,
    pub kinds: &'a [Kind],
    pub leftovers_searched: bool,
    /// Sorted as listed; `outcomes[i]` belongs to `items[i]`.
    pub items: &'a [Item],
    pub outcomes: &'a [Outcome],
    pub warnings: &'a [ScanWarning],
    pub fresh_leftovers: usize,
    pub now: SystemTime,
}

impl Report {
    pub fn new(input: &ReportInput) -> Self {
        let items = input
            .items
            .iter()
            .zip(input.outcomes)
            .map(|(item, outcome)| {
                let (status, error) = match outcome {
                    Outcome::WouldDelete => (Status::WouldDelete, None),
                    Outcome::Deleted => (Status::Deleted, None),
                    Outcome::Failed(message) => (Status::Failed, Some(message.clone())),
                };
                ItemEntry {
                    path: text(&item.path),
                    kind: item.kind.name(),
                    bundle_id: item.bundle_id.clone(),
                    size_bytes: item.size_bytes,
                    last_modified_unix: item.last_modified.and_then(unix_seconds),
                    age_days: item.last_modified.map(|time| age_days(time, input.now)),
                    status,
                    error,
                }
            })
            .collect();
        Self {
            schema_version: 1,
            dry_run: input.dry_run,
            home: text(input.home),
            app_dirs: input.app_dirs.iter().map(|dir| text(dir)).collect(),
            apps_found: input.apps_found,
            kinds: input.kinds.iter().map(|kind| kind.name()).collect(),
            leftovers_searched: input.leftovers_searched,
            items,
            warnings: input
                .warnings
                .iter()
                .map(|warning| WarningEntry {
                    path: text(&warning.path),
                    message: warning.message.clone(),
                })
                .collect(),
            summary: Summary::new(input.items, input.outcomes, input.fresh_leftovers),
        }
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn unix_seconds(time: SystemTime) -> Option<u64> {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

/// Whole days; a time in the future counts as age zero.
fn age_days(time: SystemTime, now: SystemTime) -> u64 {
    now.duration_since(time).unwrap_or(Duration::ZERO).as_secs() / 86_400
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const DAY: Duration = Duration::from_secs(86_400);

    fn item(path: &str, kind: Kind, id: Option<&str>, size: u64, age: Option<Duration>) -> Item {
        Item {
            path: PathBuf::from(path),
            kind,
            bundle_id: id.map(str::to_string),
            last_modified: age.map(|age| now() - age),
            size_bytes: size,
        }
    }

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    }

    #[test]
    fn summary_counts_outcomes() {
        let items = [
            item("/h/a", Kind::Cache, None, 300, None),
            item("/h/b", Kind::Cache, None, 200, None),
            item("/h/c", Kind::Cache, None, 100, None),
        ];
        let outcomes = [
            Outcome::Deleted,
            Outcome::Failed("Permission denied".into()),
            Outcome::WouldDelete,
        ];
        assert_eq!(
            Summary::new(&items, &outcomes, 2),
            Summary {
                found: 3,
                found_bytes: 600,
                deleted: 1,
                deleted_bytes: 300,
                failed: 1,
                fresh_leftovers: 2,
            }
        );
        assert_eq!(Summary::new(&[], &[], 0), Summary::default());
    }

    #[test]
    fn report_serializes_expected_shape() {
        let items = [
            item(
                "/Users/u/Library/Caches/Homebrew",
                Kind::Cache,
                None,
                300,
                Some(371 * DAY),
            ),
            item(
                "/Users/u/Library/Preferences/com.gone.Editor.plist",
                Kind::Leftover,
                Some("com.gone.Editor"),
                200,
                None,
            ),
        ];
        let outcomes = [
            Outcome::Deleted,
            Outcome::Failed("Operation not permitted (os error 1)".into()),
        ];
        let warnings = [ScanWarning {
            path: PathBuf::from("/Users/u/Library/Containers/com.gone.Editor"),
            message: "unreadable entries: 2".into(),
        }];
        let report = Report::new(&ReportInput {
            dry_run: false,
            home: Path::new("/Users/u"),
            app_dirs: &[
                PathBuf::from("/Applications"),
                PathBuf::from("/Users/u/Applications"),
            ],
            apps_found: 87,
            kinds: &Kind::ALL,
            leftovers_searched: true,
            items: &items,
            outcomes: &outcomes,
            warnings: &warnings,
            fresh_leftovers: 3,
            now: now(),
        });
        let value: Value = serde_json::to_value(&report).unwrap();
        assert_eq!(
            value,
            json!({
                "schema_version": 1,
                "dry_run": false,
                "home": "/Users/u",
                "app_dirs": ["/Applications", "/Users/u/Applications"],
                "apps_found": 87,
                "kinds": ["leftover", "cache", "log", "xcode", "installer"],
                "leftovers_searched": true,
                "items": [
                    {
                        "path": "/Users/u/Library/Caches/Homebrew",
                        "kind": "cache",
                        "bundle_id": null,
                        "size_bytes": 300,
                        "last_modified_unix": 1_800_000_000 - 371 * 86_400,
                        "age_days": 371,
                        "status": "deleted",
                        "error": null
                    },
                    {
                        "path": "/Users/u/Library/Preferences/com.gone.Editor.plist",
                        "kind": "leftover",
                        "bundle_id": "com.gone.Editor",
                        "size_bytes": 200,
                        "last_modified_unix": null,
                        "age_days": null,
                        "status": "failed",
                        "error": "Operation not permitted (os error 1)"
                    }
                ],
                "warnings": [
                    {
                        "path": "/Users/u/Library/Containers/com.gone.Editor",
                        "message": "unreadable entries: 2"
                    }
                ],
                "summary": {
                    "found": 2,
                    "found_bytes": 500,
                    "deleted": 1,
                    "deleted_bytes": 300,
                    "failed": 1,
                    "fresh_leftovers": 3
                }
            })
        );
    }

    #[test]
    fn dry_run_report() {
        let items = [item("/h/Library/Logs/x", Kind::Log, None, 1, Some(DAY))];
        let report = Report::new(&ReportInput {
            dry_run: true,
            home: Path::new("/h"),
            app_dirs: &[],
            apps_found: 0,
            kinds: &[Kind::Log],
            leftovers_searched: false,
            items: &items,
            outcomes: &[Outcome::WouldDelete],
            warnings: &[],
            fresh_leftovers: 0,
            now: now() - 2 * DAY,
        });
        let value = serde_json::to_value(&report).unwrap();
        assert_eq!(value["dry_run"], true);
        assert_eq!(value["kinds"], json!(["log"]));
        assert_eq!(value["leftovers_searched"], false);
        assert_eq!(value["items"][0]["status"], "would_delete");
        // Modified after `now`: counts as age zero.
        assert_eq!(value["items"][0]["age_days"], 0);
        assert_eq!(value["summary"]["deleted"], 0);
    }
}
```

### J.2 Flag, pipeline, agent reference, changelog

Patch for `crates/hx/src/cli.rs`, `crates/hx/src/commands/mac_clean/mod.rs`, `crates/hx/agents-help/mac-clean.md`, `CHANGELOG.md`:

<!-- hx:patch step=10 -->
```diff
diff --git a/CHANGELOG.md b/CHANGELOG.md
index 32c2718..8f2553a 100644
--- a/CHANGELOG.md
+++ b/CHANGELOG.md
@@ -21,6 +21,8 @@ All notable changes to hx are documented in this file. The format follows
   `30d`) and `--min-size <SIZE>` (default `1M`) set what is old enough and
   large enough to list.
 - `--dry-run` lists without deleting; `--yes` deletes without asking.
+- `--json` prints a machine-readable report, together with `--dry-run` or
+  `--yes`.
 - `--home <DIR>` and `--apps <DIR>` point the command at another home
   directory and other app directories. Systems other than macOS require
   them.
diff --git a/crates/hx/agents-help/mac-clean.md b/crates/hx/agents-help/mac-clean.md
index 1909b63..8b23378 100644
--- a/crates/hx/agents-help/mac-clean.md
+++ b/crates/hx/agents-help/mac-clean.md
@@ -10,7 +10,7 @@ permanent; there is no trash and no undo.
 
 ```
 hx mac-clean [--kind <KIND>[,<KIND>]...] [--older-than <AGE>] [--min-size <SIZE>]
-             [--home <DIR> --apps <DIR>...] [--dry-run | --yes]
+             [--home <DIR> --apps <DIR>...] [--dry-run | --yes] [--json]
 ```
 
 ### Arguments and flags
@@ -24,6 +24,7 @@ hx mac-clean [--kind <KIND>[,<KIND>]...] [--older-than <AGE>] [--min-size <SIZE>
 | `--apps <DIR>` | Search DIR for installed apps. Repeatable. When given, only these directories are searched; `/Applications`, `~/Applications` and the config file's `app_dirs` are not. Each DIR must exist. |
 | `--dry-run`, `-n` | List what would be deleted. Deletes nothing. |
 | `--yes`, `-y` | Delete everything listed, without asking. Cannot be combined with `--dry-run`. |
+| `--json` | Print one JSON report on stdout instead of the table. Requires `--dry-run` or `--yes`. |
 
 Outside a terminal, one of `--dry-run` or `--yes` is required. Without it the
 command exits with code 2 and deletes nothing.
@@ -34,10 +35,11 @@ directory mounted from another machine.
 
 ### Workflow for agents
 
-1. List: `hx mac-clean --dry-run`
-2. Read the listing. Narrow it with `--kind`, `--older-than` and `--min-size`
-   until it contains only what should go. There is no flag for choosing
-   single items; to keep one, add its name to `ignore` in the config file.
+1. List: `hx mac-clean --dry-run --json`
+2. Read `items` in the report. Narrow the listing with `--kind`,
+   `--older-than` and `--min-size` until it contains only what should go.
+   There is no flag for choosing single items; to keep one, add its name to
+   `ignore` in the config file.
 3. Delete: run the same command with `--yes` in place of `--dry-run`.
 
 Do not run `hx mac-clean --yes` unless the user asked you to clean their Mac.
@@ -98,7 +100,8 @@ An entry is listed as `leftover` when all of these hold:
    is never a leftover.
 4. Nothing that carries an identifier of that vendor was modified for at
    least `--older-than`. One recent change holds back every leftover of the
-   vendor. The number held back is printed in a note on stderr.
+   vendor. The number held back is printed in a note on stderr and is
+   `summary.fresh_leftovers` in the JSON report.
 
 Data stored under an app's display name (`~/Library/Application Support/Editor`)
 is not recognised and stays.
@@ -120,8 +123,9 @@ for longer than `--older-than` looks uninstalled. Add its directory to
   `net.java.` or `com.oracle.`. They belong to macOS or to runtimes that have
   no app bundle.
 - Names in `ignore` in the config file.
-- Entries that could not be read completely. They are counted in a warning.
-  On macOS the terminal may need Full Disk Access to read all of `~/Library`.
+- Entries that could not be read completely. They are counted in a warning
+  and listed under `warnings` in the JSON report. On macOS the terminal may
+  need Full Disk Access to read all of `~/Library`.
 
 ### Deletion
 
@@ -144,6 +148,48 @@ leftover it is the newest one among everything of the same vendor. Paths are
 shown relative to the scanned home directory, as `~/...`. Sizes are disk
 usage, not apparent file size.
 
+### JSON report
+
+```json
+{
+  "schema_version": 1,
+  "dry_run": false,
+  "home": "/Users/u",
+  "app_dirs": ["/Applications", "/Users/u/Applications"],
+  "apps_found": 87,
+  "kinds": ["leftover", "cache", "log", "xcode", "installer"],
+  "leftovers_searched": true,
+  "items": [
+    {
+      "path": "/Users/u/Library/Application Support/com.example.Editor",
+      "kind": "leftover",
+      "bundle_id": "com.example.Editor",
+      "size_bytes": 734003200,
+      "last_modified_unix": 1767900000,
+      "age_days": 371,
+      "status": "deleted",
+      "error": null
+    }
+  ],
+  "warnings": [
+    { "path": "/Users/u/Library/Containers/com.example.Old", "message": "unreadable entries: 2" }
+  ],
+  "summary": { "found": 1, "found_bytes": 734003200, "deleted": 1, "deleted_bytes": 734003200, "failed": 0, "fresh_leftovers": 0 }
+}
+```
+
+- `items` is sorted by `size_bytes`, largest first.
+- `status` is `would_delete` in a dry run, otherwise `deleted` or `failed`;
+  `error` holds the reason for `failed`.
+- `bundle_id` is set for leftovers and `null` for the other kinds.
+- `last_modified_unix` and `age_days` are `null` when the time is unknown.
+- `kinds` lists the kinds that were searched.
+- `leftovers_searched` is `false` when the `leftover` kind was not searched:
+  it was not among `kinds`, or `apps_found` is 0.
+- `warnings` lists what could not be read; those entries are not in `items`.
+- `summary.fresh_leftovers` counts leftovers held back by rule 4 above.
+- The exit code is 1 when `summary.failed` is greater than 0.
+
 ### Configuration
 
 In the hx config file:
diff --git a/crates/hx/src/cli.rs b/crates/hx/src/cli.rs
index 7768289..d17cf8c 100644
--- a/crates/hx/src/cli.rs
+++ b/crates/hx/src/cli.rs
@@ -121,6 +121,10 @@ pub struct MacCleanArgs {
     /// Delete everything listed without asking
     #[arg(short = 'y', long)]
     pub yes: bool,
+
+    /// Print one JSON report on stdout (requires --dry-run or --yes)
+    #[arg(long)]
+    pub json: bool,
 }
 
 fn parse_age_arg(text: &str) -> Result<Duration, String> {
diff --git a/crates/hx/src/commands/mac_clean/mod.rs b/crates/hx/src/commands/mac_clean/mod.rs
index 1c3896e..8dbdbc9 100644
--- a/crates/hx/src/commands/mac_clean/mod.rs
+++ b/crates/hx/src/commands/mac_clean/mod.rs
@@ -20,7 +20,7 @@ use crate::ui::progress::spinner;
 use crate::ui::prompt::{self, Selection, TerminalPrompter, Wording};
 use crate::ui::text::{RenderContext, plural};
 use dirs::{DirInputs, Dirs};
-use report::{Outcome, Summary};
+use report::{Outcome, Report, ReportInput};
 
 /// The nouns of the questions `hx mac-clean` asks.
 const WORDING: Wording = Wording {
@@ -30,7 +30,7 @@ const WORDING: Wording = Wording {
 };
 
 pub fn run(args: &MacCleanArgs, config: &Config) -> anyhow::Result<ExitCode> {
-    let mode = resolve_mode(args.dry_run, args.yes, false, all_terminals())
+    let mode = resolve_mode(args.dry_run, args.yes, args.json, all_terminals())
         .unwrap_or_else(|message| usage_error(message));
     let Dirs {
         home,
@@ -43,7 +43,10 @@ pub fn run(args: &MacCleanArgs, config: &Config) -> anyhow::Result<ExitCode> {
         config_app_dirs: &config.mac_clean.app_dirs,
     })
     .unwrap_or_else(|message| usage_error(message));
-    let show_progress = io::stderr().is_terminal();
+    // With --json, stdout carries only the report and stderr only fatal
+    // errors.
+    let human = !args.json;
+    let show_progress = human && io::stderr().is_terminal();
 
     let kinds = effective_kinds(&args.kinds, config.mac_clean.enabled_kinds()?);
     let home =
@@ -89,19 +92,21 @@ pub fn run(args: &MacCleanArgs, config: &Config) -> anyhow::Result<ExitCode> {
 
     let items = &found.items;
     let table = render::table(items, &ctx);
-    if items.is_empty() {
-        println!("Nothing to clean.");
+    if human {
+        if items.is_empty() {
+            println!("Nothing to clean.");
+            print_notes(&notes);
+            return Ok(ExitCode::SUCCESS);
+        }
+        println!("{}", table.header);
+        for row in &table.rows {
+            println!("{row}");
+        }
+        println!();
+        let total: u64 = items.iter().map(|item| item.size_bytes).sum();
+        println!("{}", render::found_line(items.len(), total));
         print_notes(&notes);
-        return Ok(ExitCode::SUCCESS);
-    }
-    println!("{}", table.header);
-    for row in &table.rows {
-        println!("{row}");
     }
-    println!();
-    let total: u64 = items.iter().map(|item| item.size_bytes).sum();
-    println!("{}", render::found_line(items.len(), total));
-    print_notes(&notes);
 
     let selected: Vec<usize> = match mode {
         Mode::DryRun => Vec::new(),
@@ -134,17 +139,34 @@ pub fn run(args: &MacCleanArgs, config: &Config) -> anyhow::Result<ExitCode> {
         outcomes[index] = match hx_mac_clean::delete(&home, &item.path) {
             Ok(()) => Outcome::Deleted,
             Err(err) => {
-                progress.suspend(|| {
-                    eprintln!("error: cannot delete {}: {err}", ctx.path(&item.path));
-                });
+                if human {
+                    progress.suspend(|| {
+                        eprintln!("error: cannot delete {}: {err}", ctx.path(&item.path));
+                    });
+                }
                 Outcome::Failed(err.to_string())
             }
         };
     }
     progress.finish_and_clear();
 
-    let summary = Summary::new(items, &outcomes, found.fresh_leftovers);
-    if mode == Mode::DryRun {
+    let report = Report::new(&ReportInput {
+        dry_run: mode == Mode::DryRun,
+        home: &home,
+        app_dirs: &app_dirs,
+        apps_found: apps.bundles(),
+        kinds: &kinds,
+        leftovers_searched: found.leftovers_searched,
+        items,
+        outcomes: &outcomes,
+        warnings: &found.warnings,
+        fresh_leftovers: found.fresh_leftovers,
+        now,
+    });
+    let summary = &report.summary;
+    if !human {
+        println!("{}", serde_json::to_string_pretty(&report)?);
+    } else if mode == Mode::DryRun {
         println!("Dry run: nothing deleted.");
     } else {
         println!(
```

### J.3 End-to-end tests

Patch for `crates/hx/tests/mac_clean.rs`:

<!-- hx:patch step=10 -->
```diff
diff --git a/crates/hx/tests/mac_clean.rs b/crates/hx/tests/mac_clean.rs
index b1dd445..5668bf7 100644
--- a/crates/hx/tests/mac_clean.rs
+++ b/crates/hx/tests/mac_clean.rs
@@ -522,6 +522,133 @@ fn mac_clean_agents_help_prints_only_its_section() {
     );
 }
 
+fn json_of(cmd: &mut assert_cmd::Command) -> serde_json::Value {
+    let assert = cmd.assert().success().stderr("");
+    serde_json::from_slice(&assert.get_output().stdout).unwrap()
+}
+
+#[test]
+fn json_dry_run_report() {
+    let hx = Hx::new();
+    let fixture = fixture();
+    let report = json_of(&mut hx.mac_clean(&fixture, &["--dry-run", "--json"]));
+    assert_eq!(report["schema_version"], 1);
+    assert_eq!(report["dry_run"], true);
+    assert_eq!(report["apps_found"], 1);
+    assert_eq!(report["leftovers_searched"], true);
+    let home = fs::canonicalize(fixture.home()).unwrap();
+    assert_eq!(report["home"], home.to_string_lossy().as_ref());
+
+    let items = report["items"].as_array().unwrap();
+    assert_eq!(items.len(), 7);
+    assert!(items.iter().all(|item| item["status"] == "would_delete"));
+    // The largest comes first.
+    let first = items[0]["path"].as_str().unwrap();
+    assert!(first.ends_with("DerivedData/Proj-abc"), "{first}");
+    let mut kinds: Vec<&str> = items
+        .iter()
+        .map(|item| item["kind"].as_str().unwrap())
+        .collect();
+    kinds.sort();
+    assert_eq!(
+        kinds,
+        [
+            "cache",
+            "installer",
+            "leftover",
+            "leftover",
+            "leftover",
+            "log",
+            "xcode"
+        ]
+    );
+    for item in items {
+        let expected = if item["kind"] == "leftover" {
+            serde_json::json!("com.gone.editor")
+        } else {
+            serde_json::Value::Null
+        };
+        assert_eq!(item["bundle_id"], expected, "{item}");
+        assert!(item["age_days"].as_u64().unwrap() >= 399, "{item}");
+    }
+    assert_eq!(report["summary"]["found"], 7);
+    assert_eq!(report["summary"]["deleted"], 0);
+    assert_all_in_place(&fixture);
+}
+
+#[test]
+fn json_yes_report() {
+    let hx = Hx::new();
+    let fixture = fixture();
+    let report = json_of(&mut hx.mac_clean(&fixture, &["--yes", "--json"]));
+    assert_eq!(report["dry_run"], false);
+    let items = report["items"].as_array().unwrap();
+    assert_eq!(items.len(), 7);
+    assert!(items.iter().all(|item| item["status"] == "deleted"));
+    for item in items {
+        assert!(
+            !Path::new(item["path"].as_str().unwrap()).exists(),
+            "{item}"
+        );
+    }
+    assert_eq!(report["summary"]["deleted"], 7);
+    assert_eq!(report["summary"]["failed"], 0);
+    for path in KEPT {
+        assert!(fixture.home().join(path).exists(), "{path} is gone");
+    }
+}
+
+#[test]
+fn json_report_carries_what_the_notes_say() {
+    let hx = Hx::new();
+    let fixture = fixture();
+    write(&fixture.library().join("Caches/com.gone.helper/blob"), 100);
+    let report =
+        json_of(&mut hx.mac_clean(&fixture, &["--kind", "leftover,log", "--dry-run", "--json"]));
+    assert_eq!(report["kinds"], serde_json::json!(["leftover", "log"]));
+    assert_eq!(report["summary"]["fresh_leftovers"], 3);
+    assert_eq!(report["summary"]["found"], 1);
+
+    let empty = fixture.tmp.path().join("no-apps");
+    fs::create_dir(&empty).unwrap();
+    let mut cmd = hx.cmd();
+    cmd.arg("mac-clean")
+        .arg("--home")
+        .arg(fixture.home())
+        .arg("--apps")
+        .arg(&empty)
+        .args(["--dry-run", "--json"]);
+    let report = json_of(&mut cmd);
+    assert_eq!(report["apps_found"], 0);
+    assert_eq!(report["leftovers_searched"], false);
+}
+
+#[test]
+fn json_empty_home_report() {
+    let hx = Hx::new();
+    let fixture = Fixture {
+        tmp: tempfile::tempdir().unwrap(),
+    };
+    fs::create_dir_all(fixture.library()).unwrap();
+    write_app(&fixture.apps(), "Player.app", "com.kept.player");
+    let report = json_of(&mut hx.mac_clean(&fixture, &["--yes", "--json"]));
+    assert_eq!(report["items"], serde_json::json!([]));
+    assert_eq!(report["summary"]["found"], 0);
+}
+
+#[test]
+fn json_requires_mode_flag() {
+    let hx = Hx::new();
+    let fixture = fixture();
+    hx.mac_clean(&fixture, &["--json"])
+        .assert()
+        .code(2)
+        .stderr(predicate::str::contains(
+            "--json requires --dry-run or --yes",
+        ));
+    assert_all_in_place(&fixture);
+}
+
 /// Makes `dir` read-only so its entries cannot be removed, runs `f`, then
 /// restores the permissions so the temp dir can be cleaned up. Returns false
 /// when permissions are not enforced (running as root).
@@ -568,3 +695,30 @@ fn failed_deletion_is_reported_and_exits_1() {
             .exists()
     );
 }
+
+#[cfg(unix)]
+#[test]
+fn failed_deletion_in_json_report() {
+    let hx = Hx::new();
+    let fixture = fixture();
+    let old_app = fixture.library().join("Logs/OldApp");
+    with_read_only(&old_app, || {
+        let assert = hx
+            .mac_clean(&fixture, &["--yes", "--json"])
+            .assert()
+            .code(1)
+            .stderr("");
+        let report: serde_json::Value =
+            serde_json::from_slice(&assert.get_output().stdout).unwrap();
+        assert_eq!(report["summary"]["failed"], 1);
+        assert_eq!(report["summary"]["deleted"], 6);
+        let failed = report["items"]
+            .as_array()
+            .unwrap()
+            .iter()
+            .find(|item| item["status"] == "failed")
+            .expect("no failed entry");
+        assert_eq!(failed["kind"], "log");
+        assert!(failed["error"].is_string(), "{failed}");
+    });
+}
```

## Appendix K. Step 11: README and AGENTS.md

Patch for `README.md`, `AGENTS.md`:

<!-- hx:patch step=11 -->
```diff
diff --git a/AGENTS.md b/AGENTS.md
index 93195d9..746d09a 100644
--- a/AGENTS.md
+++ b/AGENTS.md
@@ -6,9 +6,10 @@ from a user's point of view, see `README.md` and `hx --agents-help`.
 ## Project
 
 hx (Hyper eXperience) is a Rust CLI that automates routine
-developer-environment tasks. The first command is `hx clean`, which finds and
-deletes regenerable build and dependency directories. More commands will
-follow, each built the same way.
+developer-environment tasks. `hx clean` finds and deletes regenerable build
+and dependency directories. `hx mac-clean` finds and deletes leftovers of
+uninstalled apps and stale files in a macOS home directory.
+More commands will follow, each built the same way.
 
 - Rust stable, edition 2024, Cargo workspace (resolver 3).
 - `unsafe` is forbidden workspace-wide.
@@ -34,11 +35,14 @@ crates/hx/          binary: clap types, dispatch, rendering, prompts, exit codes
   src/main.rs         meta flags first, then config, then the command
   src/config.rs       root Config assembled from each command's section
   src/meta/           --changelog, --full-changelog, --agents-help
-  src/commands/<cmd>/ one module per command (clean: mod, render, prompt, report)
+  src/commands/<cmd>/ one module per command (clean: mod, render, report;
+                      mac_clean: mod, dirs, render, report)
+  src/ui/             shared by commands: mode table, prompts, spinner, text
   agents-help/        Markdown reference for agents, embedded in the binary
   tests/              end-to-end tests with assert_cmd
 crates/hx-core/     shared helpers: human-readable formatting, config loading
 crates/hx-clean/    domain logic of hx clean: rules, scan, filter, git guard, measure, delete
+crates/hx-mac-clean/ domain logic of hx mac-clean: locations, installed apps, scan, delete
 docs/adrs/          architecture decision records
 docs/plans/         plans and handoffs, one per user story
 CHANGELOG.md        Keep a Changelog; embedded in the binary
@@ -79,8 +83,9 @@ Every command must keep these; `hx --agents-help` promises them to users.
 1. Update `crates/hx/src/cli.rs`.
 2. Document it in `crates/hx/agents-help/` (`overview.md` for global flags
    and the command list, `<command>.md` for the command). Unit tests in
-   `src/meta/agents_help.rs` fail when a long flag, command or built-in
-   `hx clean` rule is missing from those files.
+   `src/meta/agents_help.rs` fail when a long flag, command, built-in
+   `hx clean` rule, or `hx mac-clean` kind, location or protected prefix is
+   missing from those files.
 3. For a new command: a new `crates/hx-<command>` crate, a
    `crates/hx/src/commands/<command>/` module, a `Topic` in
    `meta/agents_help.rs`, and a config section if it is configurable.
@@ -94,6 +99,10 @@ Every command must keep these; `hx --agents-help` promises them to users.
 - Never run a deleting `hx clean` (without `--dry-run`) outside a directory
   you created with `tempfile` or `mktemp -d`. It deletes permanently, and the
   machine you run on holds real projects.
+- Never run `hx mac-clean` on a real home directory. Always pass `--home` and
+  `--apps` with directories you created with `tempfile` or `mktemp -d`. It
+  deletes permanently, and on a Mac a run without them works on the owner's
+  own `~/Library`.
 - Do not change process environment variables in tests (`set_var` is
   `unsafe` in edition 2024). Pass values as arguments, or set them on the
   child process in `assert_cmd` tests.
@@ -109,7 +118,8 @@ Every command must keep these; `hx --agents-help` promises them to users.
 
 - One logical change per commit, each passing `make check` on its own.
 - Conventional Commits: `feat(clean): …`, `fix(cli): …`, `docs: …`,
-  `build: …`, `chore: …`. Scopes in use: `cli`, `core`, `clean`.
+  `build: …`, `chore: …`. Scopes in use: `cli`, `core`, `clean`,
+  `mac-clean`.
 - User-visible changes get a line under `## [Unreleased]` in `CHANGELOG.md`.
 - A release is the last commit, `release: hx X.Y.Z`, containing only the
   version in the root `Cargo.toml`, the new `CHANGELOG.md` section and
diff --git a/README.md b/README.md
index f5167b8..7f44c93 100644
--- a/README.md
+++ b/README.md
@@ -61,6 +61,92 @@ inner_markers = []              # directly inside the directory; exact name
 
 `hx --agents-help` lists the built-in rules.
 
+## `hx mac-clean`
+
+`hx mac-clean` looks through your macOS home directory for leftovers of apps
+that are no longer installed, and for caches, logs, Xcode build output and
+installers that nothing has modified for a month. It shows each one's size
+and age and deletes the ones you confirm.
+
+```console
+$ hx mac-clean
+      SIZE  KIND       MODIFIED      PATH
+   8.2 GiB  xcode      5 months ago  ~/Library/Developer/Xcode/DerivedData/Shop-bxkqzt
+   1.3 GiB  leftover   1 year ago    ~/Library/Application Support/com.example.Editor
+ 612.0 MiB  cache      3 months ago  ~/Library/Caches/Homebrew
+ 148.3 MiB  installer  8 months ago  ~/Downloads/Editor-2.1.dmg
+   4.0 KiB  leftover   1 year ago    ~/Library/Preferences/com.example.Editor.plist
+
+Found 5 items (10.2 GiB).
+Delete all 5 items (10.2 GiB)? [y]es / [e]dit selection / [N]o:
+```
+
+Answer `y` to delete everything listed, `e` to untick some rows in a
+checklist first, or press Enter to cancel.
+
+Common invocations:
+
+```bash
+hx mac-clean                         # scan your home directory, then ask
+hx mac-clean --dry-run               # list only, delete nothing
+hx mac-clean --kind cache,xcode      # only some kinds
+hx mac-clean --older-than 0d         # also what changed recently
+hx mac-clean --min-size 100M         # only the big caches, logs and builds
+```
+
+| Kind | What it is |
+|------|------------|
+| `leftover` | Preferences, saved state, containers, support files, caches and logs named after the bundle identifier of an app that is no longer installed |
+| `cache` | Entries of `~/Library/Caches` |
+| `log` | Entries of `~/Library/Logs` |
+| `xcode` | Entries of Xcode's `DerivedData`, device support and simulator cache directories |
+| `installer` | `.dmg` and `.pkg` files in `~/Downloads` |
+
+`--yes` deletes without asking and `--json` prints a machine-readable report;
+see `hx mac-clean --help`.
+
+### Safety
+
+Deletion is permanent: there is no trash and no undo. Caches, logs and Xcode
+files come back when their tools need them. Leftovers do not, and they are
+found by a rule of thumb, so read the list before you confirm:
+
+- An app counts as uninstalled when no app in `/Applications` or
+  `~/Applications` shares the first two labels of its bundle identifier
+  (`com.example`). One installed app of a vendor protects everything of that
+  vendor.
+- Its files are offered only when a preferences file, saved state or
+  container proves the identifier belonged to an app, and none of the
+  vendor's files has changed for 30 days (`--older-than`).
+- An app you keep somewhere else and have not opened for a month looks
+  uninstalled. Add its folder to `app_dirs`, or its identifier to `ignore`,
+  in the config file.
+- Files of macOS itself (`com.apple.*`) are never offered, and symlinks are
+  never followed.
+
+To leave leftovers out altogether, run
+`hx mac-clean --kind cache,log,xcode,installer`, or put
+`disable = ["leftover"]` in the config file.
+
+macOS limits what a terminal may read and delete in `~/Library`. If
+`hx mac-clean` warns that items could not be read, or fails to delete some,
+give your terminal Full Disk Access in System Settings > Privacy & Security.
+
+On systems other than macOS the command needs `--home <DIR>` and
+`--apps <DIR>`, which point it at a macOS home directory and app directory
+mounted from elsewhere.
+
+### Configuration
+
+```toml
+[mac-clean]
+disable = ["installer"]                      # kinds that are not searched
+ignore = ["com.example.tool", "Homebrew"]    # entry names that are never listed
+app_dirs = ["/Volumes/Data/Applications"]    # more directories with installed apps
+```
+
+`hx mac-clean --agents-help` has the exact rules and the list of directories.
+
 ## Other flags
 
 | Flag | Prints |
```
