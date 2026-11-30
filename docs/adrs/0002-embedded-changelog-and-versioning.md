# ADR-0002: Version and changelog are embedded in the binary

- Status: Accepted
- Date: 2026-11-30

## Context

hx must answer `hx --version`, `hx --changelog` and `hx --full-changelog`
offline, from the installed binary alone, and the answers must match the build
the user is running.

## Decision

1. One version for the whole workspace, set in `[workspace.package]` of the
   root `Cargo.toml` and inherited by every crate. `hx --version` prints
   `hx <version>` using clap's built-in version flag.
2. `CHANGELOG.md` at the workspace root is the single source. It follows
   [Keep a Changelog](https://keepachangelog.com/en/1.1.0/): an
   `## [Unreleased]` section first, then one `## [x.y.z] - YYYY-MM-DD` section
   per release, newest first. No link-reference footer, so every line belongs
   to exactly one section.
3. The `hx` binary embeds the file with `include_str!`.
   - `hx --full-changelog` prints the whole file.
   - `hx --changelog` prints the section whose heading version equals the
     running version. If there is none (a build made before the first
     release), it prints the `Unreleased` section.
   - Both print raw Markdown to stdout and exit 0. They cannot be combined.
4. A release is the last commit of a piece of work and contains only the
   version bump, the new changelog section and the resulting `Cargo.lock`
   change. Code commits come before it.
5. A unit test fails the build if the running version (other than the
   pre-release placeholder `0.0.0`) has no section in `CHANGELOG.md`.

## Consequences

- The changelog can never disagree with the binary, and needs no network.
- Forgetting the changelog entry in a release breaks the tests.
- Between releases, `hx --changelog` shows the last released section, because
  the version has not been bumped yet. That is the intended meaning of "the
  changelog for this version".
- The binary grows by the size of the changelog, which is negligible.

## Alternatives considered

- `--changelog` as "what changed since the version you last ran": needs state
  on disk and surprises users on first run.
- Generating the changelog from git history at build time: fails for builds
  from a source tarball and makes commit messages a user-facing interface.
