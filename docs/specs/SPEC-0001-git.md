# git

hx runs the user's `git`, 2.27 or later.

## Which repository git uses

- `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE` and their relatives override
  `-C <dir>`. They are set when hx is started from a git hook or alias, so hx
  removes them.
- When the `.git` entry of a directory is broken, git goes on to a repository
  further up. `GIT_CEILING_DIRECTORIES` with the parent directory prevents
  that.

## Pathspecs

Arguments after `--` are patterns: `*`, `?` and `[` match other names.
`--literal-pathspecs` turns that off.

## Questions

- `GIT_TERMINAL_PROMPT=0` stops git from asking on the terminal.
- `credential.interactive=false` stops credential helpers from opening a window,
  and an empty `GIT_ASKPASS` stops git from starting another program to ask.
- `SSH_ASKPASS_REQUIRE=force` makes OpenSSH 8.4 or later ask through the
  program in `SSH_ASKPASS` instead of on the terminal. `false` always says no.

## Commands

- `git rev-parse --show-superproject-working-tree` prints nothing, not even an
  empty line, outside a submodule.
- `git fetch` without a remote takes the one of the current branch, else
  `origin`.
- `git merge --ff-only` refuses before it touches anything when a file that
  changed upstream has local changes. With an autostash
  (`merge.autoStash`) it goes ahead and may leave conflicts;
  `--no-autostash` overrides the setting.
- Worktrees of one repository share its refs. Two fetches at once fail on
  git's locks.
- `git clone` takes an empty directory, and refuses any other that exists. It
  removes what it wrote when it fails or gets Ctrl-C.
- An address such as `ext::<command>` runs the command.
