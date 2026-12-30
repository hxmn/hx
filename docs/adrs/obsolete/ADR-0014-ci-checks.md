# ADR-0014: GitHub Actions runs the checks

- Status: obsolete since 2026-12-30: the checks run locally only
- Date: 2026-12-29
- Choice: [CHOICE-0001](../../choices/done/CHOICE-0001-ci-checks.md)

## Context

Until now the checks ran only on the developer's machine, and GitHub Actions
only built releases. The conventions ask for the slow tests in CI before a merge
(rule 61) and a daily look at published vulnerabilities (rule 58).

## Decision

1. `check.yml` runs `make format-check lint docs-build`, `make test-all` and
   `make e2e` on every pull request and on every push to `main`. The tests run
   on Linux and macOS, the two supported systems.
2. `audit.yml` runs `make audit` once a day. An advisory can appear without
   a commit, so it is not part of the checks that block a change.
3. Workflows call `make` targets and hold no check of their own. What CI runs
   can be run locally.
4. `make check` stays the gate for every commit.

## Consequences

- Code for macOS only is compiled and tested in CI, while `make check` on Linux
  does not see it. No job lints it.
- The leak tests of `make test-net` need Linux VMs with Lima and are still run
  by hand.
- `make setup` compiles cargo-deny, which adds some minutes to two jobs.
