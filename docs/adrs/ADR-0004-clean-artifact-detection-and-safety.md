# ADR-0004: How `hx clean` decides a directory is safe to offer

- Status: Accepted
- Date: 2026-11-30

## Context

`hx clean` deletes directories. Names alone are not evidence: `build`, `dist`,
`bin`, `vendor` and `target` are sometimes hand-written or committed content.
Scanning a home directory also passes through tool-managed trees (`~/.nvm`,
`~/.vscode/extensions`, `~/.cargo`) that contain `node_modules` or `target`
directories nobody should delete. A false positive costs the user real work; a
false negative costs some disk space. The design leans toward false negatives.

## Decision

### Rules

A rule has a name, a list of directory names, and markers:

- `markers`: file names expected next to the directory (in its parent). Exact
  name, or `*suffix` such as `*.csproj`.
- `inner_markers`: file names expected directly inside the directory. Exact
  name only.

A directory matches a rule when its name is in the rule's list and at least
one marker from either list exists. Every rule must have at least one marker;
name-only rules are rejected. Rules are checked in order and the first match
wins.

hx ships a built-in table of rules (Rust, Maven, sbt, Gradle, Node, Python,
Go, Composer, Zig, CMake, .NET, Swift, Elixir, Haskell, Terraform, Dart, Dune,
direnv). The user config can turn built-in rules off by name and add rules;
added rules are checked first.

Deliberately not built in: Node `dist`/`build` and Python `__pycache__`. The
first two are too often real content; the last is tiny and would flood the
list. Users can add them.

### Walk

The scan walks each root recursively. For each subdirectory, in this order:

1. VCS directories (`.git`, `.hg`, `.svn`, `.jj`) are never entered and can
   never match a rule.
2. If a rule matches, the directory is a candidate and is not entered.
3. Unmatched `node_modules` and `site-packages` are not entered. They hold
   installed packages, and packages inside them would otherwise look like
   projects.
4. Hidden directories (name starts with `.`) are not entered unless
   `--hidden` is given. Hidden artifact directories such as `.venv` are still
   found, because step 2 runs first.
5. Paths on the caller's exclude list are not entered (`~/Library` on macOS).
6. Otherwise the directory is entered.

Symlinks are never followed and a symlink is never a candidate.

### Git guard

For every candidate whose project lies inside a git work tree, hx runs
`git --literal-pathspecs -C <project> ls-files -z -- <dir>`:

- output is empty: the candidate is kept;
- output is non-empty: git tracks files in it, so it is skipped and reported;
- git exits with an error: skipped and reported as "git check failed";
- the `git` binary is missing: the candidate is kept and one warning is
  printed, because the marker check still applies.

Whether a project is inside a work tree is decided by looking for a `.git`
entry in the project directory or any ancestor, so git is not started for
projects outside any repository.

### Deletion

Immediately before deleting, hx checks again that the path is a real directory
and not a symlink, then removes it recursively and permanently.

## Consequences

- A directory is deleted only when its name, a marker and git all agree.
- Some real artifacts are missed (no marker, unusual layout, inside a hidden
  directory). Users can add rules or pass `--hidden`.
- One short-lived `git` process per candidate in a repository. Candidates are
  checked in parallel.
- `--literal-pathspecs` matters: without it a directory name containing `*`,
  `?` or `[` would be read as a glob and could report the wrong result.

## Alternatives considered

- Name match only: finds the most and is the easiest way to lose work.
- Respecting `.gitignore` instead of checking tracked files: an ignored
  directory is not necessarily regenerable (local data, secrets), and an
  artifact directory in a project without git would never be found.
- Linking a git library instead of running `git`: a heavy dependency for one
  query, and it can disagree with the user's git about repository formats.
