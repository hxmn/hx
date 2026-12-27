# hx and its root helper

## Starting

hx creates a Unix socket in a directory only the user can enter, and runs
`sudo hx __shuttle-root <socket>`. The helper starts itself again in a session
of its own; that copy connects to the socket and prints `ready`, and `sudo`
returns.

- The helper refuses a socket or directory that does not belong to `SUDO_UID`,
  or that others can enter. On Linux it also checks who is at the other end.
- hx refuses a peer that is not root.
- `sudo hx __shuttle-root --unlock` undoes what a crashed run left behind.

## Messages

One JSON object for each line, at most 64 KiB. Names are in kebab case. Both
sides are the same program, started by the same run.

- From hx: `start` (host and policy, once), `fast-path` (a UDP port, or null),
  `stop`. A socket that closes without `stop` means that hx has died.
- From the helper: `locked`, `failed`, `fast-path`, `local`, `relocked`,
  `unlocked`, `stopped`.
- The descriptor of the TUN device travels with `locked`, as `SCM_RIGHTS`.

`crates/hx-shuttle-root/src/ipc.rs` describes each one.

## `/var/run/hx-shuttle`

A reboot empties the directory, and ends every change recorded in it.

`lock` is held with `flock` by the running helper.

`state.json` is written before each change, to a temporary file that is
renamed. Another version of hx may read it after a crash, so its keys stay as
they are:

| Key | Content |
|-----|---------|
| `host` | The server as the user typed it |
| `server` | Its pinned address and port |
| `pid` | The helper that wrote the file |
| `orphaned` | hx is gone, and the lock stays |
| `changes` | What to undo, oldest first |

A change is `"filter"`, `{"pf-token": "<token>"}`, `{"tunnel": "<interface>"}`,
`"dns"`, or `{"rp-filter": {"interface": "<name>", "was": "<value>"}}`.
