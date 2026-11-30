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
