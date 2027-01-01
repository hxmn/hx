# ADR-0012: How this repository applies `docs/CONVENTIONS.md`

- Status: Accepted
- Date: 2026-12-28

Small decisions about the conventions, a line or two each.

1. `make lint` runs `scripts/check_conventions.py`, which checks what needs no
   judgement: the length of names, `test_` prefixes, the form of comments, the
   names of documents, links to them, `.PHONY`, and the head of scripts.
   Whether a name is clear stays a matter of review.
2. The files in `tests/net/` are not scripts in the sense of rule 29. They run
   as root inside throwaway VMs with the Python of the distribution and
   without `uv`. What runs on this machine is `scripts/test_net.py`.
3. Every unit test is fast, so `make test-all` adds only the documentation
   tests to `make test`. `make test` runs cargo twice, for `--lib` and for
   `--bins`: in one run cargo takes `assert_cmd`, which only the end-to-end
   tests use, for an unused dependency.
4. `make check` is everything except the leak tests, which need VMs. It builds
   the docs too, because a renamed item breaks links in doc comments.
5. `README.md` files in `docs/` are indexes and have no number. End-to-end
   scenarios are one document for each command.
6. User stories were numbered `US-01` to `US-06`. The plans took over the
   numbers: US-01 is PLAN-0001. Old commit messages keep the old form.
7. Rules 58 and 61 name CI, but hx has none. Since 0.5.0 GitHub Actions does not
   build releases either, as the owner decided on 2027-01-01: `make dist` does,
   on Linux for Linux and on a Mac for macOS. `make check` runs before every commit, and `make audit` before a
   release ([CHOICE-0001](../choices/done/CHOICE-0001-ci-checks.md)).
