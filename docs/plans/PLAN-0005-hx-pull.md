# PLAN-0005 `hx pull`: plan

| | |
|---|---|
| Status | Implemented in the commits that follow this plan |
| Date | 2026-12-22 |
| Delivers | `hx pull`, in the next release |
| Decisions | [ADR-0011](../adrs/ADR-0011-pull-fast-forward-only.md); conventions of [ADR-0001](../adrs/ADR-0001-workspace-and-crate-boundaries.md) and [ADR-0003](../adrs/ADR-0003-agent-help.md) |

## 1. Goal

**PLAN-0005.** `hx pull` goes to the git repositories inside the current
directory, fetches their changes and tries to pull them.

```
$ hx pull
STATUS    BRANCH  DETAILS            REPOSITORY
updated   main    3 commits          api
diverged  topic   2 ahead, 5 behind  web
skipped   -       detached HEAD      tools/linter

14 repositories: 1 updated, 11 up to date, 1 diverged, 1 skipped.
```

## 2. Behaviour

`hx pull [PATH]... [--fetch-only] [--hidden] [--json]`. Statuses, reasons and
the JSON report are described in `crates/hx/agents-help/pull.md`.

1. Find the repositories (`hx_pull::discover`).
2. For each, eight at a time (`hx_pull::pull_all`): leave out submodules and
   bare repositories, fetch, compare the branch with its upstream,
   fast-forward.
3. Table and summary on stdout, git's messages for failures on stderr; or one
   JSON object.

## 3. Layout

```
crates/hx-pull/src/
  scan.rs     discover(): directories with a .git entry
  git.rs      running git without prompts, parsing its porcelain output
  pull.rs     pull_all(): worktree groups, fetch, fast-forward
  model.rs    Repo, Outcome, SkipReason, Step
crates/hx/src/commands/pull/
  mod.rs      run()
  render.rs   table, summary line, errors
  report.rs   Summary, JSON report
```

## 4. Out of scope

- Merging, rebasing, stashing; branches that are not checked out.
- Updating submodules; cloning; pushing.
- Choosing the remote, or the number of repositories at once.
- A config section.
