#!/bin/sh
# Builds the test network for hx shuttle inside a throwaway Linux VM. Run it
# as root, in the VM only: it replaces the default route.
#
#   client (the VM itself)          "lab" (a network namespace)
#   wan0 192.168.77.10/24  <------>  lan0 192.168.77.1/24   router and its DNS
#                                    lo   203.0.113.1       the SSH server
#                                    lo   203.0.113.5       a site
#
# Everything the client sends out arrives on lan0, behind its packet filter.
set -eu

here=$(dirname "$0")

if [ "$(systemd-detect-virt)" = none ]; then
    echo "lab.sh: not a virtual machine, refusing" >&2
    exit 1
fi

ip netns pids lab 2>/dev/null | xargs -r kill 2>/dev/null || true
ip netns del lab 2>/dev/null || true
ip link del wan0 2>/dev/null || true

ip netns add lab
ip link add wan0 type veth peer name lan0 netns lab
ip addr add 192.168.77.10/24 brd + dev wan0
ip link set wan0 up
ip -n lab addr add 192.168.77.1/24 brd + dev lan0
ip -n lab addr add 203.0.113.1/32 dev lo
ip -n lab addr add 203.0.113.5/32 dev lo
ip -n lab link set lo up
ip -n lab link set lan0 up
# IPv6 on the link, so that leaks over it would be seen.
ip addr add 2001:db8:77::10/64 dev wan0 nodad
ip -n lab addr add 2001:db8:77::1/64 dev lan0 nodad
ip route replace default via 192.168.77.1 dev wan0 metric 1
ip -6 route replace default via 2001:db8:77::1 dev wan0 metric 1
if command -v resolvectl >/dev/null; then
    resolvectl dns wan0 192.168.77.1
    resolvectl domain wan0 '~.'
fi

mkdir -p /run/sshd
ip netns exec lab "$(command -v sshd)" -o ListenAddress=203.0.113.1 -o PidFile=/run/lab-sshd.pid
ip netns exec lab setsid python3 -B "$here/services.py" >/var/log/lab-services.log 2>&1 </dev/null &
if command -v iperf3 >/dev/null; then
    ip netns exec lab setsid iperf3 -s >/dev/null 2>&1 </dev/null &
fi
sleep 0.5
