# GitHub and GitLab

The REST APIs, as `hx clone` uses them, `curl`, which it asks them with, and
`gh` and `glab`, which know the user's login.

## Both

- A page has at most 100 entries (`per_page`). A page after the last one is an
  empty list.
- `Authorization: Bearer <token>` works for every kind of personal token.
- An error is a JSON object, usually with a `message`.
- Names of repositories in an address consist of ASCII letters, digits, `.`,
  `_` and `-`.

## GitHub

- The API is at `https://api.github.com`.
- `/users/{name}/repos` lists the public repositories of a user or an
  organization, also with the user's own token.
- `/user/repos?affiliation=owner` lists all repositories of the owner of the
  token, and `/orgs/{name}/repos` all of an organization that the token may see.
- `private` says whether a repository is private.
- `/users/{name}` has `type`: `User` or `Organization`. `/user` has the `login`
  of the owner of the token. A token of GitHub Actions or of an app has no
  owner, and gets the status 403 there.
- Names of users are compared without regard to case.
- Without a token, 60 requests an hour are allowed for each address. After that
  the status is 403 or 429, and the `message` says so.

## GitLab

- The API is at `/api/v4` on the host itself.
- `/users/{name}/projects` lists the projects in the namespace of a user that
  the token may see; without a token, the public ones. For a group or a name
  that does not exist, the status is 404 and the `message` is
  `404 User Not Found`.
- `visibility` is `public`, `internal` or `private`.
- `name` is a title and can have spaces. `path` is the name in the address.
- The page of a user is `/{name}`, its tabs are at `/users/{name}/...`.

## gh and glab

- `gh auth git-credential get` and `glab auth git-credential get` are credential
  helpers of git: they read `protocol=https` and `host=<host>` lines and an
  empty one, and print a `password=<token>` line. Without a login at that host
  they print none and fail.
- A token in the environment goes before the login. `glab` reads
  `GITLAB_TOKEN`, `GITLAB_ACCESS_TOKEN` and `OAUTH_TOKEN`, and then answers with
  it for every host it has a login at.

## curl

- `-q` as the first argument stops curl from reading `~/.curlrc`.
- `--config -` reads more options from stdin, one in a line.
- `--globoff` takes `[` and `]` in an address as they are.
