# hx agent reference

hx (Hyper eXperience) automates routine developer-environment tasks. This is
the machine-oriented reference; `hx --help` is the version for people.

## Conventions

- hx asks questions only when stdin, stdout and stderr are all terminals.
  Otherwise a command that would ask exits with code 2 and changes nothing.
  Pass the flag that answers the question (`--yes`) or avoids it
  (`--dry-run`).
  `hx disk-info` alone goes on without the password of `sudo`, and
  notes that its report is not complete.
- Results go to stdout. Prompts, progress, notes and warnings go to stderr.
- With `--json`, a command prints exactly one JSON object on stdout.
- Destructive commands accept `--dry-run`. Run that first, read the result,
  then run the same command with `--yes`.

## Exit codes

| Code | Meaning |
|------|---------|
| 0 | Success. Includes "nothing to do", a dry run, and a prompt answered "no". |
| 1 | Runtime failure: I/O error, invalid config file, or an operation failed. |
| 2 | Invalid invocation: unknown flag, bad value, or a missing `--yes`/`--dry-run` outside a terminal. |
| 130 | Interrupted with Ctrl-C. |

## Global flags

| Flag | Effect |
|------|--------|
| `--help`, `-h` | Help for people. Also `hx <command> --help`. |
| `--agents-help` | This reference. `hx <command> --agents-help` prints only that command's section. |
| `--version`, `-V` | Prints `hx <version>`. |
| `--changelog` | Changelog entry for the running version, as Markdown. |
| `--full-changelog` | The complete changelog, as Markdown. |
| `--config <FILE>` | Config file to use; also read from `HX_CONFIG`. Default: `$XDG_CONFIG_HOME/hx/config.toml`, else `~/.config/hx/config.toml`. A missing default file is fine; a missing named file is an error. |

## Commands

| Command | Purpose |
|---------|---------|
| `hx clean` | Find and delete regenerable build and dependency directories, or files with only zero bytes. |
| `hx mac-clean` | Find and delete leftovers of uninstalled apps and stale caches, logs, Xcode files and installers in a macOS home directory. |
| `hx dedup` | Delete files whose content already exists in another directory, or a second time in the same one, or replace them with links to it. |
| `hx copy` | Copy files and directories, into directories and names built from the date a photo or video was taken if asked to. Never overwrites. |
| `hx move` | The same, but moves. |
| `hx pull` | Fetch every git repository below a directory and fast-forward its current branch. Never merges, rebases or stashes. |
| `hx clone` | Clone every repository of a GitHub or GitLab profile. Skips those that are already there. |
| `hx disk-info` | Show everything about a disk: its layers, free space, drive and health. Can test it; never writes to it. |
| `hx shuttle` | Send all TCP and DNS through an SSH server and block every other way out. Do not start it unless the user asks: it cuts the network. |
| `hx completion` | `hx completion <SHELL>` prints a completion script for `bash`, `zsh`, `fish`, `elvish` or `powershell` on stdout. Reads no config file. |
