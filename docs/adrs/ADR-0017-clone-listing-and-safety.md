# ADR-0017: How `hx clone` lists repositories, and what it trusts

- Status: provisional
- Date: 2027-01-01
- Choices: [CHOICE-0008](../choices/CHOICE-0008-clone-protocol.md),
  [CHOICE-0009](../choices/CHOICE-0009-clone-which-repositories.md),
  [CHOICE-0010](../choices/CHOICE-0010-clone-existing-directories.md),
  [CHOICE-0011](../choices/CHOICE-0011-clone-login-in-git-config.md)

## Context

PLAN-0008 asks for `hx clone`: take the link to a profile on GitHub or GitLab,
clone all its repositories, skip those that are there. Their names and
addresses come from a server, which for a self-hosted GitLab can be anyone's.

## Decision

### Asking the forge

- The REST API, through the `curl` of the system. hx already downloads with it
  (ADR-0010), it uses the certificates and proxy variables of the system, and
  hx needs no HTTP library. `~/.curlrc` is not read, because its options can
  change what curl prints.
- `github.com` is GitHub. Every other host is asked as a GitLab server, because
  those are often self-hosted, and is told apart by its answer.
- Pages are read until one brings nothing new. Forges may return short pages
  before the last one, and the other way to know, the `Link` header, would have
  to be parsed.
- Redirects are not followed. The API needs none, and a token can then reach
  only the host it is meant for.

### Tokens

- From the variables that `gh` and `glab` read: `GH_TOKEN`, `GITHUB_TOKEN` and
  `GITLAB_TOKEN`. Else from the user's login in these programs, if they are
  installed. hx has no setting for it, so that no secret ends up in a config
  file.
- hx asks them as git does, with `auth git-credential`. Both answer in the same
  form, and only for a host the user has logged in to.
- A login that the forge refuses is an error. Listing the public repositories
  instead would hide that the private ones are missing. Without any token hx
  lists those, and a note says so.
- `GITLAB_TOKEN` is sent only to the host in `GITLAB_HOST`, else `gitlab.com`,
  and only over HTTPS. Otherwise a link to a foreign server would collect it.
- curl reads it from stdin. Other users can see the arguments of a process.
- hx does not give it to git. Cloning uses the user's ssh keys and credential
  helpers, as `hx pull` will later. A private repository cloned over HTTPS gets
  `gh` or `glab` as a credential helper in its own configuration, for the host
  of the profile, if there is a login.

### Cloning

- `git clone`, run as in `hx pull`: eight at once, without questions
  (ADR-0011). The code that runs git moved to `hx-core`, since domain crates do
  not depend on each other (ADR-0001).
- Nothing that exists is changed, so this is not a destructive command: it
  does not ask, and `--json` needs no other flag.
- The name of a repository becomes the name of a directory only if it consists
  of ASCII letters, digits, `.`, `_` and `-`, as on both forges, and is not
  `.`, `..` or `.git`. A clone into `.git` would put the files of a stranger
  where git looks for hooks and settings.
- Only `https`, `http` and `ssh` addresses are given to git. `ext::` ones run
  commands.

### Exit code

1 if a repository could not be cloned; the others are cloned anyway. Skipped
ones do not count, so that the command can be repeated to get what is new.

## Consequences

- `curl` is needed besides `git`.
- Without a token only public repositories are found, and GitHub allows 60
  requests an hour. A run takes two for up to 100 repositories.
- With a token from a variable and no login, private repositories are listed but
  still need `--ssh` or a credential helper to be cloned.
- Private repositories of other GitHub users are not listed, even if the user
  may read them: GitHub has no list of them by owner.

## Alternatives considered

- An HTTP library (`ureq`): one tool less to need, but about ten more crates
  and a second set of certificates next to that of the system.
- Listing with `gh` and `glab` themselves: it would work only for those who have
  them, and public repositories need no login.
- Giving the token to git: private repositories would work without a credential
  helper, but the next `hx pull` would fail on them.
