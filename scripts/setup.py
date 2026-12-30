#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.15"
# dependencies = ["plumbum>=1.9"]
# ///
"""Installs what the development of hx needs: make setup"""

import platform
import sys
import tomllib
from pathlib import Path

from plumbum import FG, local

REPOSITORY = Path(__file__).resolve().parent.parent
CARGO_DENY = "0.22.3"

# Only make test-net needs these; each is also the name of a Homebrew formula.
NET_TOOLS = {"limactl": "lima", "zig": "zig", "cargo-zigbuild": "cargo-zigbuild"}


def main():
    if "rustup" not in local:
        sys.exit("setup: install rustup first: https://rustup.rs")
    cpu = "aarch64" if platform.machine() in ("arm64", "aarch64") else "x86_64"
    toolchain = tomllib.loads((REPOSITORY / "rust-toolchain.toml").read_text())["toolchain"]
    # rustup before 1.28 needs the version, and updates itself here; before 1.24 it ignores the file.
    install = ["toolchain", "install", toolchain["channel"], "--profile", "minimal"]
    for component in toolchain["components"]:
        install += ["--component", component]
    local["rustup"][(*install, "--target", f"{cpu}-unknown-linux-musl")] & FG
    local["cargo"]["fetch", "--locked"] & FG
    local["cargo"]["install", "--locked", f"cargo-deny@{CARGO_DENY}"] & FG

    missing = [formula for tool, formula in NET_TOOLS.items() if tool not in local]
    if missing and "brew" in local:
        local["brew"][("install", *missing)] & FG
    elif missing:
        print(f"setup: make test-net also needs {', '.join(missing)}", file=sys.stderr)


if __name__ == "__main__":
    main()
