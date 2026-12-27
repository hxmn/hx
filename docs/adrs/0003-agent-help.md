# ADR-0003: Separate help for AI agents behind `--agents-help`

- Status: Accepted
- Date: 2026-11-30

## Context

hx is used by people and by AI agents. `--help` is written for people: short,
scannable, focused on common use. An agent needs different things, stated
exactly: which flags make a command non-interactive, what goes to stdout and
stderr, exit codes, the JSON schema, and what is safe to run unattended.

## Decision

1. `hx --help` and `hx <command> --help` stay the clap-generated human help.
2. `hx --agents-help` prints a Markdown reference for agents and exits 0.
   `hx <command> --agents-help` prints only that command's section. It is one
   global flag, not `--agents help`.
3. The reference is hand-written Markdown in `crates/hx/agents-help/`
   (`overview.md` plus one file per command), embedded with `include_str!`.
   The top-level output is the overview followed by every command section, so
   one call gives an agent everything.
4. Unit tests keep it honest: every long flag clap knows for a command must
   appear in that command's file, every global flag and every command name
   must appear in `overview.md`, and every built-in clean rule name must
   appear in `clean.md`.
5. Conventions that the reference promises and every command must keep:
   - hx prompts only when stdin, stdout and stderr are all terminals.
     Otherwise a command that would ask exits with code 2.
   - Results go to stdout; prompts, progress, notes and warnings go to stderr.
   - `--json` prints exactly one JSON object on stdout.
   - Destructive commands have `--dry-run` and a flag that skips the prompt.
   - Exit codes: 0 success, 1 runtime failure, 2 invalid invocation,
     130 interrupted.

6. Flags that describe hx, and `hx completion`, do not read the config: a
   broken config file must not break the start of a shell.

## Consequences

- Adding a flag without documenting it for agents fails the tests.
- The prose itself is not checked; reviewers must read it when behaviour
  changes.
- Agents get stable, greppable Markdown rather than output shaped for a
  terminal width.

## Alternatives considered

- JSON description of the CLI: easy for programs, but models read Markdown
  better and the behavioural rules do not fit a schema.
- Generating the agent reference from clap metadata: always in sync, but it
  cannot express workflows, safety rules or output schemas, which are the
  reason the flag exists.
