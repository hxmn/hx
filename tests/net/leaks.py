"""Leak tests for hx shuttle, inside the network that lab.sh builds.

    sudo python3 leaks.py HX USER [SCENARIO...]

Runs hx as USER while probe.py tries every way out, and captures the packets
where they arrive, behind the packet filter of the client. A packet that the
guarantee does not name fails the test.
"""

import contextlib
import os
import pty
import re
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import probe

HERE = Path(__file__).parent
SITE, SERVER, ROUTER = probe.SITE, probe.SERVER, probe.ROUTER
LINK = (
    f"(tcp and dst {SERVER} and dst port 22)"
    " or (udp and src port 68 and dst port 67 and"
    " (dst 255.255.255.255 or dst net 192.168.0.0/16))"
)
LAN = (
    "dst host 172.16.5.1 or (dst net 192.168.0.0/16 and not dst port 53"
    " and not dst host 192.168.77.255 and not dst host 192.168.77.0"
    " and not dst host 192.168.5.255 and not dst host 192.168.64.255)"
)

failures = []


def check(what, ok, detail=""):
    print(f"  {'ok  ' if ok else 'FAIL'} {what}" + (f": {detail}" if detail and not ok else ""), flush=True)
    if not ok:
        failures.append(what)


def sh(command, timeout=10):
    try:
        done = subprocess.run(
            command, shell=True, text=True, timeout=timeout, stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        )
        return done.returncode, done.stdout.strip()
    except subprocess.TimeoutExpired:
        return 124, "timed out"


def wait(condition, seconds):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if condition():
            return True
        time.sleep(0.05)
    return False


def state():
    """Everything hx may change, without what changes by itself."""
    text = sh(
        "ip -br addr; ip route show table all; ip -6 route show table all; ip rule;"
        " nft list ruleset; resolvectl dns; resolvectl domain; cat /etc/resolv.conf;"
        " grep . /proc/sys/net/ipv4/conf/*/rp_filter"
    )[1]
    text = re.sub(r"packets \d+ bytes \d+|expires \d+sec|valid_lft \d+sec", "", text)
    return sorted(line for line in text.splitlines() if "fe80:" not in line and "ff00::" not in line)


class Capture:
    """Records what leaves every physical interface."""

    def __init__(self, folder):
        self.files, self.running = [], []
        links = [("ip netns exec lab", "lan0", "in")]
        for link in os.listdir("/sys/class/net"):
            if os.path.exists(f"/sys/class/net/{link}/device"):
                links.append(("", link, "out"))
        for prefix, link, direction in links:
            file = f"{folder}/{link}.pcap"
            command = f"{prefix} tcpdump -Z root -i {link} -Q {direction} -U -n -s 128 -w {file} ip or ip6"
            self.running.append(subprocess.Popen(command.split(), stderr=subprocess.DEVNULL))
            self.files.append(file)
        wait(lambda: all(os.path.exists(file) for file in self.files), 5)

    def stop(self):
        time.sleep(0.3)
        for process in self.running:
            process.terminate()
            process.wait()

    def packets(self, expression, files=None):
        for file in files or self.files:
            args = ["tcpdump", "-r", file, "-n", "-tt", expression]
            for line in subprocess.run(args, text=True, capture_output=True).stdout.splitlines():
                moment, _, packet = line.partition(" ")
                with contextlib.suppress(ValueError):
                    yield float(moment), f"{Path(file).stem}: {packet}"


class Scenario:
    def __init__(self, hx, user, folder, allowed=LINK):
        self.hx, self.user, self.folder, self.allowed = hx, user, folder, allowed
        self.windows, self.opened = [], None
        self.capture = Capture(folder)
        self.probes = [
            subprocess.Popen([sys.executable, "-B", HERE / "probe.py"], stderr=subprocess.DEVNULL),
            subprocess.Popen(
                ["ip", "netns", "exec", "box", sys.executable, "-B", HERE / "probe.py", "--forwarded"]
            ),
        ]
        self.open_since = time.time()
        time.sleep(1.2)
        self.open_until = time.time()
        self.before = state()

    # --- hx ---

    def command(self, *args):
        env = ["env", "-u", "SSH_CONNECTION", "-u", "SUDO_UID"]
        return ["runuser", "-u", self.user, "--", *env, str(self.hx), "shuttle", *args]

    def start(self, *args, host=SERVER):
        self.log = f"{self.folder}/hx-{time.monotonic_ns()}.log"
        args = self.command(host, "--server-binary", str(self.hx), "--dead-after", "3s", *args)
        with open(self.log, "w") as log:
            self.process = subprocess.Popen(
                args, stdin=subprocess.DEVNULL, stdout=log, stderr=log, start_new_session=True
            )

    def output(self):
        return Path(self.log).read_text()

    def ups(self):
        return len(re.findall(r"^\S+ up", self.output(), re.M))

    def wait_up(self, times=1, seconds=15):
        up = wait(lambda: self.ups() >= times or self.process.poll() is not None, seconds)
        up = up and self.process.poll() is None
        check("hx is up", up, self.output())
        if not up:
            raise RuntimeError("hx is not up")

    def pid(self):
        """hx itself, not runuser in front of it."""
        return int(sh(f"pgrep -u {self.user} -f 'hx shuttle {SERVER}' | head -1")[1])

    def finish(self, sent, code, seconds=10):
        self.unlocked()
        if sent:
            os.kill(self.pid(), sent)
        with contextlib.suppress(subprocess.TimeoutExpired):
            self.process.wait(seconds)
        check(f"hx exits with {code}", self.process.returncode == code, f"{self.process.returncode} {self.output()}")

    # --- the lock ---

    def locked(self, name):
        self.unlocked()
        self.opened = (name, time.time())

    def unlocked(self):
        if self.opened:
            self.windows.append((*self.opened, time.time()))
            self.opened = None

    def hold(self, name, seconds=1.0):
        """The lock must hold under this name for a while."""
        self.locked(name)
        time.sleep(seconds)

    def tunnelled(self):
        code, seen = sh(f"curl -s -m 5 http://{SITE}/")
        check("TCP goes through the server", seen == SITE, f"{code} {seen}")
        code, seen = sh("getent ahostsv4 example.com | head -1")
        check("names are resolved on the server", seen.startswith(SITE), f"{code} {seen}")

    def offline(self):
        code, _ = sh(f"curl -s -m 2 http://{SITE}/")
        check("there is no internet", code != 0)

    def restored(self):
        wait(lambda: state() == self.before, 3)
        after = state()
        gone = [f"- {line}" for line in self.before if line not in after]
        new = [f"+ {line}" for line in after if line not in self.before]
        check("routes, DNS and filter are as before", after == self.before, "\n".join(gone + new))
        seen = sh(f"curl -s -m 3 http://{SITE}/")[1]
        check("the network is open again", seen.startswith("192.168.77."), seen)

    def close(self):
        self.unlocked()
        for process in self.probes:
            process.kill()
            process.wait()
        self.capture.stop()
        lan = self.capture.files[:1]
        unseen = [
            name for name, expression in probe.SEEN.items()
            if not any(self.open_since <= t <= self.open_until for t, _ in self.capture.packets(expression, lan))
        ]
        check("every probe was seen before the lock", not unseen, ", ".join(unseen))
        leaks = list(self.capture.packets(f"not ({self.allowed})"))
        for name, start, end in self.windows:
            found = [packet for t, packet in leaks if start <= t <= end]
            shown = "\n".join(sorted(set(found))[:8])
            check(f"no leak: {name} ({end - start:.1f} s)", not found, f"{len(found)} packets\n{shown}")


def kill_ssh(user):
    sh(f"pkill -KILL -u {user} -x ssh")


def server(present):
    sh(f"ip -n lab addr {'add' if present else 'del'} {SERVER}/32 dev lo")


# --- scenarios ---


def steady(s):
    s.start()
    s.wait_up()
    s.locked("up")
    s.tunnelled()
    for name, command, expected in [
        ("a refused port", f"curl -s -m 5 http://{SITE}:9/", 7),
        ("an unknown host", "curl -s -m 5 http://192.0.2.1/", 7),
        ("IPv6", "curl -s -m 5 'http://[2001:db8:1::1]/'", 7),
    ]:
        begun = time.monotonic()
        code, _ = sh(command)
        check(f"{name} fails at once", code == expected and time.monotonic() - begun < 1, str(code))
    code, seen = sh(f"dig +short +tries=1 +time=3 @{ROUTER} example.com")
    check("queries to the router are answered by the server", seen == SITE, seen)
    code, _ = sh(f"curl -s -m 1 http://{ROUTER}/ --interface wan0")
    check("the local network is blocked", code != 0)

    s.unlocked()
    sh("nft delete table inet hx_shuttle")
    back = wait(lambda: sh("nft list table inet hx_shuttle")[0] == 0, 7)
    check("the filter comes back when it is removed", back)
    s.hold("after the filter was removed by hand", 2)
    s.tunnelled()
    s.finish(signal.SIGINT, 130)
    s.restored()


def outage(s):
    s.start("--exec", f"echo $HX_SHUTTLE_HOST: $HX_SHUTTLE_REASON >> {s.folder}/exec")
    s.wait_up()
    s.locked("ssh killed")
    kill_ssh(s.user)
    wait(lambda: s.ups() >= 2, 10)
    s.wait_up(2)
    s.tunnelled()
    s.locked("server unreachable")
    server(False)
    time.sleep(5)
    s.offline()
    time.sleep(2)
    server(True)
    s.wait_up(3, 20)
    s.tunnelled()
    s.locked("network changed")
    sh("ip link set wan0 down; ip addr flush dev wan0; ip addr add 192.168.77.20/24 brd + dev wan0; ip link set wan0 up;"
       " ip addr add 2001:db8:77::10/64 dev wan0 nodad;"
       " ip route replace default via 192.168.77.1 dev wan0 metric 1; ip -6 route replace default via 2001:db8:77::1 dev wan0 metric 1")
    s.wait_up(4, 25)
    s.tunnelled()
    ran = Path(f"{s.folder}/exec").read_text().splitlines()
    check("the command ran once for each outage", len(ran) == 3 and all(r.startswith(SERVER) for r in ran), str(ran))
    s.unlocked()
    s.finish(signal.SIGTERM, 0)
    s.before = [line.replace("192.168.77.10", "192.168.77.20") for line in s.before]
    s.before.sort()
    s.restored()


def crash(s):
    s.start()
    s.wait_up()
    s.locked("hx got SIGKILL")
    os.kill(s.pid(), signal.SIGKILL)
    time.sleep(1.5)
    s.offline()
    code, text = sh(" ".join(s.command("203.0.113.9")))
    check("another host is refused", code == 2 and "--unlock" in text, f"{code} {text}")
    s.locked("resuming while the server is unreachable")
    server(False)
    code, text = sh(" ".join(s.command(SERVER, "--server-binary", str(s.hx), "--dead-after", "3s")), 20)
    check("a failed resume says that the lock is still on", code == 1 and "still locked" in text, f"{code} {text}")
    s.offline()
    server(True)
    s.locked("resuming after the crash")
    s.start()
    s.wait_up()
    s.tunnelled()
    s.locked("the root helper got SIGKILL")
    sh("pkill -KILL -f __shuttle-root")
    time.sleep(1.5)
    s.locked("both are dead")
    sh(f"pkill -KILL -u {s.user} -f 'hx shuttle {SERVER}'")
    time.sleep(1)
    s.offline()
    s.unlocked()
    code, text = sh(" ".join(s.command("--unlock")))
    check("--unlock works", code == 0, f"{code} {text}")
    s.restored()
    code, text = sh(" ".join(s.command("--unlock")))
    check("--unlock works again", code == 0, f"{code} {text}")


def restore(s):
    s.start("--restore", "--exec", f"curl -s -m 5 http://{SITE}/ > {s.folder}/exec")
    s.wait_up()
    s.hold("up with --restore")
    s.unlocked()
    kill_ssh(s.user)
    s.finish(None, 1)
    ran = Path(f"{s.folder}/exec").read_text()
    check("the command ran with the network restored", ran.startswith("192.168.77."), ran)
    s.restored()
    s.start("--restore")
    s.wait_up()
    s.hold("up with --restore again", 0.5)
    s.unlocked()
    os.kill(s.pid(), signal.SIGKILL)
    s.restored()


def lan(s):
    # The network claims that all of 172.0.0.0/8 is local. Only a part is private.
    private, public = "172.16.5.1", "172.217.0.5"
    sh(f"ip -n lab addr add {private}/32 dev lo; ip -n lab addr add {public}/32 dev lo;"
       " ip -n lab route add 172.16.5.10 dev lan0; ip addr add 172.16.5.10/8 dev wan0")
    s.before = state()
    check("the public address answers", sh(f"ping -c 1 -W 1 {public}")[0] == 0)
    s.start("--lan")
    s.wait_up()
    s.locked("--lan in a network with a false mask")
    s.tunnelled()
    code, seen = sh(f"curl -s -m 3 --interface wan0 http://{ROUTER}/")
    check("the local network is open", seen.startswith("192.168.77."), f"{code} {seen}")
    check("the private part is open", sh(f"ping -c 1 -W 1 {private}")[0] == 0)
    check("the public part is blocked", sh(f"ping -c 2 -i 0.2 -W 1 {public}")[0] != 0)
    s.finish(signal.SIGTERM, 0)
    s.restored()


def terminal(s):
    """Ctrl-C and a closed terminal, which signal every program at once."""
    for name, code in [("Ctrl-C", 130), ("closed terminal", 0)]:
        s.log = f"{s.folder}/{name}.log"
        Path(s.log).write_text("")
        os.chmod(s.log, 0o666)
        pid, master = pty.fork()
        if pid == 0:
            args = s.command(SERVER, "--server-binary", str(s.hx), "--dead-after", "3s")
            # runuser would keep the terminal's signals from hx.
            script = " ".join(args[4:]) + f" > '{s.log}' 2>&1"
            script = f"echo go; exec {script}"
            uid = sh(f"id -u {s.user}")[1], sh(f"id -g {s.user}")[1]
            os.execvp("setpriv", ["setpriv", f"--reuid={uid[0]}", f"--regid={uid[1]}", "--init-groups",
                                  "env", f"HOME={os.path.expanduser('~' + s.user)}", "sh", "-c", script])
        up = wait(lambda: s.ups() == 1, 15)
        check("hx is up", up, s.output())
        s.hold(f"up, before {name}", 0.5)
        s.unlocked()
        if code:
            os.write(master, b"\x03")
        else:
            os.close(master)
        done = []

        def ended():
            found, status = os.waitpid(pid, os.WNOHANG)
            if found:
                done.append(os.waitstatus_to_exitcode(status))
            return found

        wait(ended, 10)
        check(f"{name}: hx exits with {code}", done == [code], f"{done} {s.output()}")
        s.restored()


SCENARIOS = {f.__name__: f for f in (steady, outage, crash, restore, lan, terminal)}


def box(present):
    """A network behind NAT, like the one of a container."""
    sh("ip netns del box; ip link del box0; nft delete table ip box")
    if present:
        code, text = sh(
            "set -e; ip netns add box; ip link add box0 type veth peer name eth0 netns box;"
            " ip addr add 10.99.0.1/30 dev box0; ip link set box0 up;"
            " ip -n box addr add 10.99.0.2/30 dev eth0; ip -n box link set eth0 up;"
            " ip -n box route add default via 10.99.0.1; echo 1 > /proc/sys/net/ipv4/ip_forward;"
            " nft 'table ip box { chain nat { type nat hook postrouting priority 100;"
            " ip saddr 10.99.0.0/30 masquerade; }; }'"
        )
        check("the container network is built", code == 0, text)


def main():
    hx, user, *names = sys.argv[1:]
    for name in names or SCENARIOS:
        print(name, flush=True)
        code, text = sh(f"sh {HERE}/lab.sh")
        check("the lab is built", code == 0, text)
        box(True)
        with tempfile.TemporaryDirectory(prefix="hx-leaks-") as folder:
            os.chmod(folder, 0o777)
            scenario = Scenario(Path(hx).resolve(), user, folder)
            if name == "lan":
                scenario.allowed = f"{LINK} or {LAN}"
            try:
                SCENARIOS[name](scenario)
            except Exception as error:
                check(f"{name} ran to its end", False, repr(error))
            finally:
                scenario.close()
                sh(f"pkill -KILL -u {user} -f 'hx shuttle'; {hx} shuttle --unlock", 15)
        box(False)
    print(f"{len(failures)} failed" if failures else "no leaks")
    sys.exit(bool(failures))


if __name__ == "__main__":
    main()
