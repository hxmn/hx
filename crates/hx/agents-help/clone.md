## hx clone

Clones every repository of a GitHub or GitLab profile into a directory. What
is already there is skipped and never changed, so it asks nothing, has no
`--yes`, and can be repeated to get what is new. To update the clones, use
`hx pull`.

### Synopsis

```
hx clone <LINK> [DIR] [--ssh] [--json]
```

### Arguments and flags

| Flag | Effect |
|------|--------|
| `LINK` | The link to a profile, such as `https://github.com/octocat`, `gitlab.com/octocat` or `https://git.example.com/octocat`. |
| `DIR` | Directory to clone into, created if it is missing. Default: the current directory. |
| `--ssh` | Clone over SSH instead of HTTPS. |
| `--json` | Print one JSON report on stdout instead of the table. Needs no other flag. |

The number and size of the repositories are not known before the run, and
nothing limits them. Ask the user before you clone a large profile.

### Which repositories

- All that the profile owns, forks and archived ones included.
- `github.com` is GitHub, and a link to an organization works like one to a
  user. Every other host is asked as a GitLab server. GitLab groups and GitHub
  Enterprise Server are not supported.
- Private ones need a login or a token. hx takes the first of: `GH_TOKEN` or
  `GITHUB_TOKEN` for GitHub, or `GITLAB_TOKEN` for the host in `GITLAB_HOST`,
  else `gitlab.com`; the user's login in `gh` for GitHub, or in `glab` for the
  host of the link. Links with `http://` to a GitLab server use neither.
- Without either, only public repositories are found, and a note on stderr says
  so, but not with `--json`. A login or token that is not valid is an error.
- GitHub lists private repositories only of the user who is logged in and of
  organizations.

### What happens to each one

`git clone` runs into a directory with the name of the repository, for up to 8
at once, and a failure does not stop the others. Git and ssh cannot ask for a
password, a passphrase or an unknown host key; the repository fails instead.
Submodules are not cloned.

A private repository cloned over HTTPS gets `gh` or `glab` as the credential
helper in its `.git/config` if the user has a login there, so later pulls and
pushes work. With only a token from a variable, git needs `--ssh` or a
credential helper of the user.

| `status` | Meaning |
|----------|---------|
| `cloned` | It is there now. |
| `skipped` | A git repository of that name was there before. hx does not compare its remote. Only counted in the table output, not listed. |
| `failed` | It is not there; see `error`. Also when something of that name exists that is no git repository. |

Exit code 1 means that a repository has the status `failed`, or that the
profile could not be read. In the second case there is no report.

### JSON report

```json
{
  "schema_version": 1,
  "forge": "github",
  "host": "github.com",
  "user": "octocat",
  "repositories": [
    {
      "name": "Hello-World",
      "path": "/home/u/sources/Hello-World",
      "url": "https://github.com/octocat/Hello-World.git",
      "private": false,
      "status": "cloned",
      "error": null
    }
  ],
  "summary": { "found": 1, "private": 0, "cloned": 1, "skipped": 0, "failed": 0 }
}
```

- `forge` is `github` or `gitlab`.
- `repositories` is sorted by `name` and has every repository of the profile
  that hx may see.
- `private` is true for everything that not everybody may read, so also for
  internal GitLab projects. In `summary` it counts them.
- `error` holds git's own message for `failed`.
