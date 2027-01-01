# `hx clone`

## Setup

A small HTTP server on this machine plays a GitLab server with one user, `u`.
The user has the repositories `one` and `two`, which the server also hands out
to git. The git configuration of the machine is not read. The tests end early
where git or curl is not installed.

GitHub is always at `github.com`, so its side is covered by unit tests in
`crates/hx-clone/src/list/tests.rs`. So are the logins of `gh` and `glab`, which
are used only over HTTPS, in `crates/hx-clone/src/token.rs`.

## Scenarios

| Scenario | Expected |
|----------|----------|
| `clones_what_is_missing_and_skips_the_rest` | Both repositories are in a new directory with their files; a second run changes nothing, keeps a local change, and exits 0 |
| `a_repository_that_fails_does_not_stop_the_others` | A file named `one` is in the way: it stays, `two` is cloned, git's message is on stderr, exit 1 |
| `json_lists_every_repository` | One object on stdout, nothing on stderr |
| `a_token_is_not_sent_without_https` | The server sees no `Authorization` header, although `GITLAB_TOKEN` and `GITLAB_HOST` are set |
| `an_unknown_user_is_an_error` | The name on stderr, exit 1, and no directory is created |
| `a_link_to_something_else_is_a_usage_error` | Exit 2 for a link to a repository and for a bare name |
