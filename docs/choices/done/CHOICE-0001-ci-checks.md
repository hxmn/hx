# CHOICE-0001: CI checks

- **Status:** accepted
- **Changed to:** keep the checks local. GitHub Actions only builds releases.
- **Question:** The conventions expect CI to run the slow tests and a daily audit, but hx ran no
  checks on GitHub on purpose. Which one holds?
- **Options:** keep the checks local; run them in GitHub Actions as well.
- **Chosen:** GitHub Actions as well, because rules 58 and 61 name CI. See
  [ADR-0014](../../adrs/obsolete/ADR-0014-ci-checks.md).
- **If changed:** delete `.github/workflows/check.yml` and `audit.yml`, mark ADR-0014 obsolete, and
  say in `AGENTS.md` and `README.md` that the checks run locally only.
