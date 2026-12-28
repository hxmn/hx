# ssh, sshd and sudo

## ssh

- An argument that starts with a dash is an option, also where a host is
  expected.
- `ssh -G <host>` prints the configuration for a host without connecting. It
  lists every option this version knows. `ForkAfterAuthentication` and
  `StdinNull` are unknown before OpenSSH 8.7, and an unknown option is an
  error.
- `ProxyCommand` expands `%`, so a literal one is `%%`, and is run by the
  user's shell.
- When a connection behind a `ProxyCommand` ends, ssh prints the reason first
  and `Connection closed by UNKNOWN` last.
- `ServerAliveInterval` times `ServerAliveCountMax` is how long ssh waits for a
  silent server.

## sshd

- The command is run by the user's login shell, which may be fish or tcsh.
  Text in single quotes reaches `sh` unchanged in all of them, as long as it
  has no single quote, backslash, exclamation mark or line break.
- Login scripts may print anything before the command's own output, also
  without a final line break.
- By default (`MaxStartups`), sshd starts to drop logins when ten are under way.

## sudo

- The prompt can be set with the variable `SUDO_PROMPT`. A `sudo` that does
  not know the variable ignores it; an unknown option would be an error.
- `SUDO_UID` holds the id of the user who called it.
