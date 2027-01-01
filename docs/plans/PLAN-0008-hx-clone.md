# PLAN-0008 `hx clone`: plan

| | |
|---|---|
| Status | Implemented in the commits that follow this plan |
| Date | 2027-01-01 |
| Delivers | `hx clone`, in the next release |
| Decisions | [ADR-0017](../adrs/ADR-0017-clone-listing-and-safety.md); [CHOICE-0008](../choices/CHOICE-0008-clone-protocol.md), [CHOICE-0009](../choices/CHOICE-0009-clone-which-repositories.md), [CHOICE-0010](../choices/CHOICE-0010-clone-existing-directories.md) |

## 1. Goal

**PLAN-0008.** `hx clone` takes the link to a profile on GitHub or GitLab and
clones all its repositories. A repository that is already in the folder is
skipped.

```
$ hx clone https://github.com/octocat
STATUS  REPOSITORY
cloned  Hello-World
cloned  Spoon-Knife

8 repositories: 2 cloned, 6 skipped (already there).
```

## 2. Behaviour

`hx clone <LINK> [DIR] [--ssh] [--json]`. Statuses and the JSON report are
described in `crates/hx/agents-help/clone.md`.

1. Read the link (`hx_clone::Profile`).
2. Ask the API of the forge for the repositories, page by page
   (`hx_clone::list_repositories`), with a token if the environment has one.
3. Clone those that are missing, eight at a time (`hx_clone::clone_all`).
4. Table and summary on stdout, git's messages for failures on stderr; or one
   JSON object.

## 3. Layout

```
crates/hx-core/src/git.rs    running git without prompts, from hx-pull
crates/hx-clone/src/
  profile.rs  Profile, Forge: reading the link
  token.rs    Token: which variable holds one, and who may see it
  api.rs      one request, with curl
  list.rs     list_repositories(): endpoints and pages
  clone.rs    clone_all(): what exists, what is safe, git clone
crates/hx/src/commands/clone/
  mod.rs      run()
  render.rs   table, summary line, errors
  report.rs   Summary, JSON report
```

## 4. Steps

- [x] Facts checked against both APIs ([SPEC-0009](../specs/SPEC-0009-forges.md)).
- [x] Running git moved to `hx-core`.
- [x] Domain crate with unit tests.
- [x] Command, help, agent reference, end-to-end tests against a local server.
- [x] A run against GitHub and GitLab.

## 5. Out of scope

- GitLab groups, GitHub Enterprise Server, other forges.
- Leaving out forks or archived repositories; gists, snippets and wikis.
- Updating what is already there: `hx pull` does that.
- A config section.
