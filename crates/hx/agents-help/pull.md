## hx pull

Finds the git repositories below the given paths, fetches each one, and
fast-forwards its checked-out branch to the upstream. It never merges,
rebases, stashes or switches branches, so it asks nothing and has no
`--yes`. What cannot be fast-forwarded is reported and left as it is.

### Synopsis

```
hx pull [PATH]... [--fetch-only] [--hidden] [--json]
```

### Arguments and flags

| Flag | Effect |
|------|--------|
| `PATH...` | Directories to search recursively. Default: the current directory. |
| `--fetch-only` | Fetch, then report what could be pulled. Branches and files stay as they are; remote-tracking branches such as `origin/main` are updated. |
| `--hidden` | Also search inside hidden directories. |
| `--json` | Print one JSON report on stdout instead of the table. Needs no other flag. |

### Which repositories

- Every directory with a `.git` entry, worktrees included. The search does
  not go on inside a repository, except when that repository is a `PATH`
  itself.
- Not entered: hidden directories (unless `--hidden`), `node_modules`,
  `site-packages`, symlinks, and `~/Library` on macOS.
- A repository that contains `PATH` is not pulled. Pass its top directory.

### What happens to each one

`git fetch` runs first, from the remote of the checked-out branch, else
`origin`. Then `git merge --ff-only` runs if the upstream has new commits and
the branch has none of its own. Up to 8 repositories are worked on at once,
and a failure does not stop the others.

Uncommitted changes are kept. If a changed file also changed upstream, git
refuses, nothing in that repository changes, and the status is `failed`.

Git and ssh cannot ask for a password, a passphrase or an unknown host key;
the repository fails instead. ssh agents and credential helpers work. Hooks
and other settings of each repository apply, as with `git pull`: do not run
this on repositories the user does not trust.

| `status` | Meaning |
|----------|---------|
| `updated` | Fast-forwarded by `behind` commits. |
| `behind` | Only with `--fetch-only`: could be fast-forwarded by `behind` commits. |
| `up_to_date` | Nothing new upstream. `ahead` commits are not pushed. Only counted in the table output, not listed. |
| `diverged` | Both sides have commits. Someone has to merge or rebase; ask the user which. |
| `skipped` | Nothing to pull; see `reason`. |
| `failed` | Git reported an error; see `reason` and `error`. |

| `reason` | With `status` | Meaning |
|----------|---------------|---------|
| `submodule` | `skipped` | The repository around it decides its commit. Not fetched. |
| `bare` | `skipped` | No working tree. Not fetched. |
| `no_remote` | `skipped` | No remote is configured. |
| `detached_head` | `skipped` | No branch is checked out, also during a rebase. |
| `no_commits` | `skipped` | The checked-out branch has no commit yet. |
| `no_upstream` | `skipped` | The branch has no upstream configured. |
| `upstream_gone` | `skipped` | The configured upstream branch does not exist. |
| `read` | `failed` | Git could not read the repository. |
| `fetch` | `failed` | The fetch failed. |
| `fast_forward` | `failed` | Git refused to fast-forward, usually because of uncommitted changes. |

Exit code 1 means that a repository has the status `failed`, or `diverged`
without `--fetch-only`. The others were still pulled.

### JSON report

```json
{
  "schema_version": 1,
  "fetch_only": false,
  "roots": ["/home/u/sources"],
  "repositories": [
    {
      "path": "/home/u/sources/app",
      "branch": "main",
      "upstream": "origin/main",
      "status": "updated",
      "ahead": 0,
      "behind": 3,
      "reason": null,
      "error": null
    }
  ],
  "warnings": [
    { "path": "/home/u/sources/locked", "message": "Permission denied (os error 13)" }
  ],
  "summary": {
    "found": 1, "updated": 1, "behind": 0, "up_to_date": 0,
    "diverged": 0, "skipped": 0, "failed": 0
  }
}
```

- `repositories` is sorted by `path` and has every repository found.
- `ahead` and `behind` count commits after the fetch and before the
  fast-forward. They are `null` when `skipped` or `failed`.
- `branch` and `upstream` are `null` when there is none, or when it was not
  read.
- `error` holds git's own message for `failed`.
- `warnings` lists directories that could not be searched.
