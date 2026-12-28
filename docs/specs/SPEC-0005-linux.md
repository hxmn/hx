# Linux

## nftables

- `nft -f -` applies its whole input in one transaction.
- `delete table` fails when there is no such table. Declaring it first makes
  the pair succeed in either case.
- An empty list of elements is a syntax error. A set without `elements` is
  empty.
- `postrouting` sees sent and forwarded packets. A DNAT in `output` changes
  the target after the first routing decision, so the interface is final only
  in `postrouting`.

## Reverse path filter

- `/proc/sys/net/ipv4/conf/<interface>/rp_filter`: 0 is off, 1 strict, 2
  loose. The higher one of `all` and the interface counts.
- A strict filter drops the answers to a socket that is bound to a physical
  interface while the routes lead somewhere else.

## Interfaces and names

- `/sys/class/net/<interface>/type` is 1 for Ethernet and Wi-Fi, 512 for PPP
  and 65534 for a TUN device.
- Routes and the settings of systemd-resolved belong to an interface and
  disappear with it.
- `resolv.conf(5)`: without a `nameserver` line, the resolver is the local
  machine.
- `ip monitor` prints a line for each change of an interface, address or
  route.
