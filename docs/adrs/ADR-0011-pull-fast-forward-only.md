# ADR-0011: How `hx pull` finds repositories and what it may change

- Status: Accepted
- Date: 2026-12-22

## Context

PLAN-0005 asks for `hx pull`: go to every git repository inside the current
directory, fetch its changes and try to pull them. It works on many
repositories at once, most of which the user is not thinking about, so
nothing it does may need attention later or lose work.

## Decision

### Which repositories

- A repository is a directory with a `.git` entry: a directory, or the file
  of a worktree or submodule.
- The search stops at a repository, because working trees are large and
  clones inside them usually belong to a build. A root is searched even when
  it is a repository itself: people keep clones inside a "meta" repository,
  and naming the directory says that they want what is inside.
- A repository around the root is not pulled: the request is about what is
  inside.
- Hidden directories, `node_modules`, `site-packages` and `~/Library` are not
  entered, as in `hx clean`. Tools keep clones of their own in hidden ones.
- Submodules are skipped. The repository around them records their commit.

### Only fast-forwards

- `git fetch`, then `git merge --ff-only @{upstream}` on the checked-out
  branch. `pull.rebase` and similar settings do not apply.
- A diverged branch is reported and left alone. Merging or rebasing is a
  decision for each branch, and either can stop halfway with conflicts, in
  many repositories at once.
- Uncommitted changes are no reason to skip a repository. Git refuses, before
  it changes anything, when they are in the way. `--no-autostash` is passed
  because applying a stash can leave conflicts.
- So the command cannot lose work, and is not a destructive command in the
  sense of `AGENTS.md`: it does not ask, has no `--yes`, and `--json` needs
  no other flag.
- The flag that leaves branches alone is `--fetch-only`, not `--dry-run`,
  which promises that nothing changes. A fetch moves remote-tracking
  branches, and without it there is nothing to report.

### No questions

Eight repositories are worked on at once. Git and ssh therefore run without
a way to ask: `GIT_TERMINAL_PROMPT=0`, and `SSH_ASKPASS_REQUIRE=force` with a
program that always fails. Setting `GIT_SSH_COMMAND` to use `BatchMode` would
override the user's `core.sshCommand`. A repository that needs an answer
fails, with git's message.

Worktrees of one repository share its refs and take turns, or their fetches
would fail on git's locks.

### Exit code

1 if a repository failed or has diverged, because it was not pulled, as with
`git pull`. Skipped repositories have nothing to pull and do not count. With
`--fetch-only`, diverged ones do not count either.

## Consequences

- The `git` command is needed, 2.27 or later. Credentials, proxies, hooks and
  settings work as the user configured them.
- OpenSSH before 8.4 does not know `SSH_ASKPASS_REQUIRE` and may still ask.
- After a pull, submodules can be behind the commit their repository
  records, as after `git pull`.
- Branches that are not checked out stay behind.

## Alternatives considered

- `git pull` with the user's settings: less surprising to some, but it can
  leave repositories in the middle of a merge or rebase.
- `git pull --ff-only`: the same effect in one step, but whether the fetch
  failed or the branch diverged would have to be read from messages.
- A git library (`git2`, `gix`): no `git` needed, but credential helpers, ssh
  settings and hooks would behave differently from the user's git.
- `git fetch --all`: one dead remote of an old fork would fail a repository
  that can be pulled.
