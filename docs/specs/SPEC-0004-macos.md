# macOS

## App bundles

- `CFBundleIdentifier` in `Info.plist` names a bundle. The file is XML or
  binary.
- macOS bundles keep it in `Contents/`. Bundles in the iOS layout keep it at
  the top.
- Safari is a symlink in `/Applications` on recent versions.
- Only an app with windows or a sandbox writes to `Library/Preferences`,
  `Library/Saved Application State`, `Library/Containers` and
  `Library/Application Scripts`. Command-line tools use the other directories
  of `Library` too.

## pf

- The stock `/etc/pf.conf` evaluates the anchors `com.apple/*` in alphabetical
  order. `quick` makes the verdict of a rule final.
- A state lets its connection pass without looking at the rules again, also
  after they have changed. Rules keep state unless they say `no state`.
- Each direction is evaluated on its own. A state made by an inbound rule of
  another anchor also passes the answers.
- An empty list is a syntax error, in a table as well as for ports. A table
  without elements can be declared with `persist`.
- `pfctl -E` prints `Token : 1234567890`; `pfctl -X <token>` gives it back.
- `pfctl -n` only parses. It needs neither root nor an enabled pf.

## Interfaces and routes

- `netstat -rn` shortens networks: `default`, `127`, `169.254`, `192.168.1`,
  `10/8`. An address without a prefix length stands for 8 bits per part.
- The flag `I` marks a route that only sockets bound to its interface use.
- The routes of a TUN device disappear with it.
- A socket is bound to an interface by its number. The scope of a link-local
  address such as `fe80::1%en0` is that number.
- `route -n monitor` prints a line for each change of an interface or route. A
  change of network comes as a burst of them.
- Values set with `scutil` below `State:` live in memory and are gone after a
  reboot.

## TUN device

- The system chooses the name, `utunN`.
- Each packet has four bytes in front: `AF_INET` or `AF_INET6` in network byte
  order.
