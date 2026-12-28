#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.15"
# dependencies = ["plumbum>=1.9"]
# ///
"""Runs the leak tests of hx shuttle in Linux VMs: make test-net

    scripts/test_net.py [SCENARIO...]

Needs Lima, cargo-zigbuild and the musl target of this machine's CPU. The VMs
hx-net-debian and hx-net-ubuntu are created on the first run and kept. Nothing
here touches the network of the machine itself.
"""

import platform
import shlex
import shutil
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from plumbum import FG, ProcessExecutionError, ProcessTimedOut, local

REPOSITORY = Path(__file__).resolve().parent.parent
VMS = {"hx-net-debian": "debian-13", "hx-net-ubuntu": "ubuntu-24.04"}
PACKAGES = "nftables tcpdump curl python3 openssh-server openssh-client dnsutils psmisc"
LIMIT = 300

# The lab needs a key that lets the user in on the "server".
PREPARE = rf"""
set -e
test -f ~/.hx-net-ready || {{
    sudo apt-get update -q
    sudo DEBIAN_FRONTEND=noninteractive apt-get install -qy {PACKAGES}
    touch ~/.hx-net-ready
}}
test -f ~/.ssh/id_ed25519 || {{
    ssh-keygen -q -t ed25519 -N '' -f ~/.ssh/id_ed25519
    cat ~/.ssh/id_ed25519.pub >> ~/.ssh/authorized_keys
}}
printf 'Host 203.0.113.1\n  StrictHostKeyChecking no\n  UserKnownHostsFile /dev/null\n  LogLevel ERROR\n' > ~/.ssh/config
sudo rm -rf /tmp/hx-net; mkdir /tmp/hx-net
"""


def in_vm(vm, *command):
    return local["limactl"][("shell", "--workdir", "/", vm, *command)]


def prepare(vm, template):
    limactl = local["limactl"]
    if vm not in limactl("list", "-q", retcode=None).split():
        size = ("--cpus", "2", "--memory", "2", "--disk", "10")
        create = ("create", "--tty=false", "--name", vm, *size, "--mount-none")
        limactl[(*create, f"template:{template}")] & FG
    limactl["start", "--tty=false", vm] & FG
    in_vm(vm, "sh", "-c", PREPARE) & FG


def is_finished(vm):
    try:
        last = in_vm(vm, "tail", "-n", "1", "/tmp/hx-net/log").run(timeout=6)[1]
    except (ProcessExecutionError, ProcessTimedOut):
        return False
    return last.startswith("exit")


def run_scenarios(vm, work, scenarios):
    """Returns the log of the tests. The lock may cut the shell of the VM, so
    they run on their own and end their log with a line this waits for."""
    pack = local["tar"]["--no-xattrs", "-cf", "-", "-C", work, "."].with_env(COPYFILE_DISABLE="1")
    (pack | in_vm(vm, "tar", "xf", "-", "-C", "/tmp/hx-net"))()
    names = " ".join(map(shlex.quote, scenarios))
    tests = (
        f"sudo timeout -k 5 {LIMIT} python3 -B leaks.py ./hx $(id -un) {names}; "
        'echo "exit $?"'
    )
    detached = f"setsid nohup sh -c {shlex.quote(tests)} > log 2>&1 < /dev/null &"
    in_vm(vm, "sh", "-c", f"cd /tmp/hx-net; {detached}")()
    deadline = time.monotonic() + LIMIT
    while not is_finished(vm) and time.monotonic() < deadline:
        time.sleep(2)
    return in_vm(vm, "cat", "/tmp/hx-net/log")()


def main():
    scenarios = sys.argv[1:]
    cpu = "aarch64" if platform.machine() in ("arm64", "aarch64") else "x86_64"
    target = f"{cpu}-unknown-linux-musl"
    with local.cwd(REPOSITORY), tempfile.TemporaryDirectory() as work:
        build = ("zigbuild", "--release", "--target", target, "--target-dir", "target/zig")
        local["cargo"][(*build, "-p", "hx")] & FG
        # One after the other: Lima creates its key on the first start.
        for vm, template in VMS.items():
            prepare(vm, template)
        lab = REPOSITORY / "tests/net"
        binary = REPOSITORY / "target/zig" / target / "release/hx"
        for file in (binary, lab / "lab.sh", *lab.glob("*.py")):
            shutil.copy(file, work)
        with ThreadPoolExecutor() as pool:
            runs = {vm: pool.submit(run_scenarios, vm, work, scenarios) for vm in VMS}

    failed = False
    for vm, run in runs.items():
        print(f"== {vm}")
        if error := run.exception():
            print(error)
            failed = True
            continue
        print(run.result(), end="")
        failed |= "exit 0" not in run.result().splitlines()
    sys.exit(failed)


if __name__ == "__main__":
    main()
