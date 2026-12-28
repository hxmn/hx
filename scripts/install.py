#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.15"
# dependencies = ["plumbum>=1.9"]
# ///
"""Installs hx and its shell completions, or removes them: make install"""

import argparse
import os
from pathlib import Path

from plumbum import FG, local

REPOSITORY = Path(__file__).resolve().parent.parent
COMPLETIONS = {
    "bash": "bash-completion/completions/hx",
    "zsh": "zsh/site-functions/_hx",
    "fish": "fish/vendor_completions.d/hx.fish",
}


def install_root(prefix):
    if prefix:
        return prefix
    for name in ("CARGO_INSTALL_ROOT", "CARGO_HOME"):
        if value := os.environ.get(name):
            return Path(value)
    return Path.home() / ".cargo"


def share_dir(prefix):
    if prefix:
        return prefix / "share"
    return Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--prefix", type=lambda text: Path(text).expanduser().absolute())
    parser.add_argument("--uninstall", action="store_true")
    args = parser.parse_args()

    root = install_root(args.prefix)
    files = {shell: share_dir(args.prefix) / path for shell, path in COMPLETIONS.items()}
    cargo = local["cargo"]
    if args.uninstall:
        for file in files.values():
            file.unlink(missing_ok=True)
        cargo["uninstall", "hx", "--root", root] & FG
        return

    cargo["install", "--locked", "--path", REPOSITORY / "crates/hx", "--root", root] & FG
    hx = local[str(root / "bin/hx")]
    for shell, file in files.items():
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(hx("completion", shell))
        print(f"  Installed {shell} completions to {file}")
    print(f"  zsh finds them when {files['zsh'].parent} is on its $fpath")


if __name__ == "__main__":
    main()
