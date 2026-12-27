# `hx pull`

## Setup

`origin` has one commit more than its clones `work/new` and `work/diverged`.
`work/diverged` also has a commit of its own. The git configuration of the
machine is not read. The tests end early where git is not installed.

## Scenarios

| Scenario | Expected |
|----------|----------|
| `pulls_the_repositories_below_the_current_directory` | `work/new` has the new commit, `work/diverged` is reported and unchanged, exit 1; a second run on `work/new` has nothing to do |
| `fetch_only_changes_no_files` | Only remote-tracking branches move, exit 0 |
| `json_lists_every_repository` | One entry for each repository, sorted by path; `origin` is skipped, because it has no remote |
| `a_failed_fetch_shows_what_git_said` | Git's message on stderr, exit 1 |
| `nothing_found_is_a_success` | "No git repositories found.", exit 0 |
