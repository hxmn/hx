#!/bin/sh
# Runs the leak tests of hx shuttle in Linux VMs: make test-net
#
#   tests/net/run.sh [SCENARIO...]
#
# Needs Lima, cargo-zigbuild and the musl target of this machine's CPU. The
# VMs hx-net-debian and hx-net-ubuntu are created on the first run and kept.
# Nothing here touches the network of the machine itself.
set -eu

cd "$(dirname "$0")/../.."
case "$(uname -m)" in
    arm64 | aarch64) target=aarch64-unknown-linux-musl ;;
    *) target=x86_64-unknown-linux-musl ;;
esac
packages="nftables tcpdump curl python3 openssh-server openssh-client dnsutils psmisc"
limit=300

work=$(mktemp -d)
trap 'rm -r "$work"' EXIT

in_vm() { # VM COMMAND
    limactl shell --workdir / "$1" sh -c "$2"
}

prepare() { # VM TEMPLATE
    if ! limactl list -q 2>/dev/null | grep -qx "$1"; then
        limactl create --tty=false --name "$1" --cpus 2 --memory 2 --disk 10 --mount-none "template:$2"
    fi
    limactl start --tty=false "$1"
    # The lab needs a key that lets the user in on the "server".
    in_vm "$1" "
        set -e
        test -f ~/.hx-net-ready || {
            sudo apt-get update -q
            sudo DEBIAN_FRONTEND=noninteractive apt-get install -qy $packages
            touch ~/.hx-net-ready
        }
        test -f ~/.ssh/id_ed25519 || {
            ssh-keygen -q -t ed25519 -N '' -f ~/.ssh/id_ed25519
            cat ~/.ssh/id_ed25519.pub >> ~/.ssh/authorized_keys
        }
        printf 'Host 203.0.113.1\n  StrictHostKeyChecking no\n  UserKnownHostsFile /dev/null\n  LogLevel ERROR\n' > ~/.ssh/config
        sudo rm -rf /tmp/hx-net; mkdir /tmp/hx-net"
}

# The lock may cut the shell of the VM, so the tests run on their own and
# write a log. This waits for its last line.
run() { # VM SCENARIOS
    COPYFILE_DISABLE=1 tar --no-xattrs -cf - -C "$work" . | limactl shell --workdir / "$1" tar xf - -C /tmp/hx-net
    in_vm "$1" "cd /tmp/hx-net; setsid nohup sh -c '
        sudo timeout -k 5 $limit python3 -B leaks.py ./hx \$(id -un) $2; echo \"exit \$?\"
    ' > log 2>&1 < /dev/null &"
    waited=0
    until timeout 6 limactl shell --workdir / "$1" tail -n 1 /tmp/hx-net/log 2>/dev/null | grep -q '^exit'; do
        sleep 2
        waited=$((waited + 2))
        [ $waited -lt $limit ] || break
    done
    in_vm "$1" "cat /tmp/hx-net/log" >"$work/$1.log"
}

cargo zigbuild --release --target "$target" --target-dir target/zig -p hx
# One after the other: Lima creates its key on the first start.
prepare hx-net-debian debian-13
prepare hx-net-ubuntu ubuntu-24.04
cp "target/zig/$target/release/hx" tests/net/*.py tests/net/lab.sh "$work"

run hx-net-debian "$*" &
run hx-net-ubuntu "$*" &
wait

failed=0
for vm in hx-net-debian hx-net-ubuntu; do
    echo "== $vm"
    cat "$work/$vm.log"
    grep -qx 'exit 0' "$work/$vm.log" || failed=1
done
exit $failed
