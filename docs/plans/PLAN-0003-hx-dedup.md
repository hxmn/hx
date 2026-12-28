# PLAN-0003 `hx dedup`: plan

| | |
|---|---|
| Status | Implemented in the commits that follow this plan |
| Date | 2026-12-01 |
| Delivers | hx 0.3.0: `hx dedup` |
| Builds on | hx 0.2.0 at commit `de52278` (`release: hx 0.2.0`) |
| Decisions | [ADR-0008](../adrs/ADR-0008-dedup-matching-cache-and-replacement.md); conventions of [ADR-0001](../adrs/ADR-0001-workspace-and-crate-boundaries.md), [ADR-0002](../adrs/ADR-0002-embedded-changelog-and-versioning.md), [ADR-0003](../adrs/ADR-0003-agent-help.md) |

## 1. Goal

**PLAN-0003.** `hx dedup --duplicates DIR --originals DIR` hashes the files of
the originals, walks the duplicates, and deletes every file whose content is
already present in the originals. Hashes are cached in the home directory.
`--mode delete|symlink|hardlink` chooses between deleting a duplicate and
replacing it with a link to its original. Without arguments, the command asks
for both directories, scans, shows what it would do and asks for
confirmation.

```
$ hx dedup
? Directory with duplicates: ~/Downloads/phone-export
? Directory with originals: ~/Pictures/library
      SIZE  DUPLICATE                               ORIGINAL
   4.1 MiB  ~/Downloads/phone-export/IMG_0012.jpg   ~/Pictures/library/2026/06/IMG_0012.jpg
   3.8 MiB  ~/Downloads/phone-export/IMG_0013.jpg   ~/Pictures/library/2026/06/IMG_0013.jpg
  12.0 MiB  ~/Downloads/phone-export/clip copy.mov  ~/Pictures/library/2026/06/clip.mov

Found 3 duplicates (19.9 MiB).
Delete all 3 files (19.9 MiB)? [y]es / [e]dit selection / [N]o: y
Deleted 3 files (19.9 MiB); removed 1 empty directory.
```

## 2. Decisions

| Topic | Decision | Record |
|-------|----------|--------|
| Structure | New domain crate `hx-dedup`; command module `crates/hx/src/commands/dedup/`. | ADR-0001 |
| Match | Same content, anywhere below an originals directory. Duplicates are not compared with each other. | ADR-0008 |
| Hash | BLAKE3; only files whose size occurs on both sides are hashed; in parallel. | ADR-0008 |
| Cache | `$XDG_CACHE_HOME/hx/dedup-hashes.json`, else `~/.cache/hx/dedup-hashes.json`; key: canonical path, size, mtime (ns), inode. | ADR-0008 |
| Safety | Roots must not overlap. Symlinks never followed. Same-inode pairs skipped. Byte-for-byte comparison right before acting. | ADR-0008 |
| Modes | `delete` (default; then removes the directories it emptied), `symlink` (absolute), `hardlink` (same device). Links replace the file by rename, never leaving it missing. | ADR-0008 |
| Interaction | Missing directories are asked for in a terminal; the rest as in `hx clean`: list, `[y]es / [e]dit / [N]o`, `--dry-run`, `--yes`, `--json`. | ADR-0008 |
| Version | Released as hx 0.3.0. | ADR-0002 |

New library: `blake3 = "1.8"`. Everything else is already in the workspace.

## 3. Behaviour contract

### 3.1 Command line

```
hx dedup [--duplicates <DIR>] [--originals <DIR>]... [--mode <MODE>]
         [--min-size <SIZE>] [--hidden] [--dry-run | --yes] [--json]
```

| Flag | Behaviour |
|------|-----------|
| `--duplicates <DIR>` | The directory to remove duplicates from. Asked for when missing (3.2). |
| `--originals <DIR>` | A directory with the files to keep. Repeatable. Asked for (once) when missing. |
| `--mode <MODE>` | `delete` (default), `symlink` or `hardlink`. |
| `--min-size <SIZE>` | Smallest file considered, on both sides. Default `1`. Syntax of `hx mac-clean --min-size`. |
| `--hidden` | Also consider hidden files and the contents of hidden directories. |
| `--dry-run`, `-n` | List only. Conflicts with `--yes`. |
| `--yes`, `-y` | Act on everything listed without asking. |
| `--json` | One JSON object on stdout. Requires `--dry-run` or `--yes`. |

### 3.2 Pipeline

1. Resolve the mode with `ui::mode::resolve_mode` (usage error, exit 2).
2. Directories: a missing `--duplicates` / `--originals` is asked for when
   all standard streams are terminals and `--json` is absent; otherwise
   usage error `pass --duplicates <DIR> and --originals <DIR>`. Cancelled
   question: `Nothing changed.`, exit 0. Interrupted: exit 130.
3. Canonicalise every directory (`error: cannot scan DIR: REASON`, exit 1;
   not a directory is the same error). Overlap of duplicates with an
   originals directory: usage error. `--mode hardlink` with a root on
   another device than the duplicates root: usage error.
4. Load the cache (`hx_core::dirs::cache_dir` + `dedup-hashes.json`).
5. Scan (`hx_dedup::find`): walk both sides, keep files of at least
   `--min-size`, hash files whose size occurs on both sides (cache first,
   checkpoint every 30 s), match. Spinner shows `Hashing N/M files…`.
6. Prune and save the cache.
7. List, select by mode, act (`hx_dedup::apply`) in listed order, continue
   after a failure; in `delete` mode remove emptied directories.
8. Summary line or JSON report. Exit 1 if any file failed.

### 3.3 Human output

stdout: table `SIZE  DUPLICATE  ORIGINAL`, sorted by duplicate path; empty
line; `Found N duplicates (X).`; and finally one of

- `Dry run: nothing changed.`
- `Deleted N files (X); removed M empty directories.` (the second part only
  when M > 0)
- `Replaced N files with symlinks (X).` / `… with hardlinks (X).`
- any of these followed by `; K failed.`

`No duplicates found.` when the list is empty. Paths are shown relative to
the current directory when below it, else as `~/…`, else absolute.

stderr: questions, spinner, errors per failed file, and notes:

- `note: N files are already hard links of their originals` (already_linked)
- `warning: left out N files that could not be read`
- `warning: hash cache not used: REASON` (unreadable or unwritable cache)

### 3.4 JSON report (schema version 1)

```json
{
  "schema_version": 1,
  "dry_run": false,
  "mode": "delete",
  "duplicates": "/home/u/Downloads/phone-export",
  "originals": ["/home/u/Pictures/library"],
  "cache": "/home/u/.cache/hx/dedup-hashes.json",
  "files": [
    {
      "path": "/home/u/Downloads/phone-export/IMG_0012.jpg",
      "original": "/home/u/Pictures/library/2026/06/IMG_0012.jpg",
      "size_bytes": 4299161,
      "status": "deleted",
      "error": null
    }
  ],
  "warnings": [{ "path": "/home/u/Pictures/library/locked", "message": "Permission denied (os error 13)" }],
  "summary": {
    "duplicate_files": 120, "original_files": 48210, "hashed": 310, "cache_hits": 0,
    "already_linked": 0, "found": 1, "found_bytes": 4299161,
    "done": 1, "done_bytes": 4299161, "failed": 0, "removed_dirs": 0
  }
}
```

`status`: `would_delete`, `would_symlink`, `would_hardlink` in a dry run;
otherwise `deleted`, `symlinked`, `hardlinked` or `failed`. `cache` is null
without a cache.

## 4. Layout

```
  Cargo.toml                          ~ blake3, hx-dedup; version 0.3.0
  crates/hx-core/src/dirs.rs          + cache_dir()
  crates/hx-dedup/                    +
    src/lib.rs                          re-exports
    src/model.rs                        Mode, FileInfo, Match, Warning
    src/walk.rs                         walk(): regular files below a root
    src/hash.rs                         Hash, hash_file(), same_content()
    src/cache.rs                        HashCache: load, lookup, insert, prune, save
    src/find.rs                         find(): candidates, hashing, matching; check_roots()
    src/apply.rs                        apply(): verify, delete/symlink/hardlink; remove_emptied_dirs()
  crates/hx/
    agents-help/dedup.md              +
    agents-help/overview.md           ~ command row
    src/cli.rs                        ~ DedupArgs
    src/main.rs                       ~ dispatch, Topic::Dedup
    src/meta/agents_help.rs           ~ Topic::Dedup, tests
    src/ui/prompt.rs                  ~ Wording gets a verb
    src/commands/dedup/               +
      mod.rs                            run(): the pipeline
      ask.rs                            asking for missing directories
      dirs.rs                           canonical, non-overlapping directories
      render.rs                         table and summary lines
      report.rs                         Outcome, Summary, JSON report
    tests/dedup.rs                    + end-to-end tests
```

## 5. Steps (one commit each, `make check` green after each)

0. `docs: add ADR-0008 and the US-03 plan`
1. `feat(core): locate the hx cache directory` — `hx_core::dirs::cache_dir`.
2. `feat(dedup): walk and hash files` — crate skeleton, model, walk, hash.
3. `feat(dedup): cache file hashes` — `HashCache`.
4. `feat(dedup): find duplicates of originals` — `find`, `check_roots`.
5. `feat(dedup): delete duplicates or replace them with links` — `apply`,
   `remove_emptied_dirs`.
6. `refactor(cli): let the prompt name its action` — `Wording::verb`.
7. `feat(cli): add hx dedup` — flags, prompts, table, agent reference,
   end-to-end tests, changelog.
8. `refactor(cli): move the directory checks of hx dedup into a module`
   — keeps `mod.rs` well below 300 lines once `--json` is in.
9. `feat(cli): add --json report to hx dedup`
10. `docs: describe hx dedup in the README and AGENTS.md`
11. `release: hx 0.3.0`

## 6. Testing

- Domain tests on `tempfile` trees: walk skips symlinks and hidden entries;
  candidates by size; cache reuse and invalidation by size/mtime; prune;
  corrupt and foreign-version cache; matching across names; same-inode skip;
  overlap refusal; each mode; verification failure when content changed;
  replacing never leaves the path missing; empty directories removed only
  when emptied.
- End-to-end tests always pass `XDG_CACHE_HOME` pointing at a temp dir, so
  the real cache is never touched, and only work on temp trees.
- The directory question is tested through a trait with a scripted fake.

## 7. Out of scope

- Comparing duplicates among themselves; finding duplicates inside the
  originals.
- Moving to the Trash; reflinks (copy-on-write clones).
- Keeping the replaced file's permissions or times.
- A flag for the cache location, or for turning it off.
- Choosing single files from the command line; `--exclude`.
