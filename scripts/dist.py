#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.15"
# dependencies = ["plumbum>=1.9"]
# ///
"""Builds the release archives this machine can build: make dist

Linux builds the four Linux archives with cargo-zigbuild, a Mac the two macOS
ones. They go to target/dist/v<version>, with a .sha256 file for each,
SHA256SUMS, and the notes of the release in notes.md.
"""

import hashlib
import shutil
import sys
import tarfile
import tomllib
from pathlib import Path

from plumbum import FG, local

REPOSITORY = Path(__file__).resolve().parent.parent
GLIBC = "2.35"
TARGETS = {
    "linux": [
        "x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu",
        "x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl",
    ],
    "darwin": ["aarch64-apple-darwin", "x86_64-apple-darwin"],
}  # fmt: skip
DOCUMENTS = ["README.md", "CHANGELOG.md", "LICENSE-MIT", "LICENSE-APACHE"]


def release_notes(version):
    """The section of the version in CHANGELOG.md, without its heading."""
    text = (REPOSITORY / "CHANGELOG.md").read_text()
    _, found, rest = text.partition(f"\n## [{version}]")
    notes = rest.partition("\n")[2].partition("\n## [")[0].strip()
    if not found or not notes:
        sys.exit(f"CHANGELOG.md has no section for {version}")
    return notes + "\n"


def without_owner(entry):
    entry.uid = entry.gid = 0
    entry.uname = entry.gname = ""
    return entry


def build(targets, output):
    command = ["build"]
    if sys.platform == "linux":
        command = ["zigbuild"]
    command += ["--release", "--locked", "-p", "hx", "--target-dir", output]
    for target in targets:
        suffix = f".{GLIBC}" if target.endswith("-gnu") else ""
        command += ["--target", target + suffix]
    local["rustup"]["target", "add", *targets] & FG
    local["cargo"][command] & FG


def main():
    targets = TARGETS.get(sys.platform)
    if not targets:
        sys.exit(f"no release targets for {sys.platform}")
    manifest = tomllib.loads((REPOSITORY / "Cargo.toml").read_text())
    version = manifest["workspace"]["package"]["version"]
    notes = release_notes(version)
    output = REPOSITORY / "target/release-build"
    with local.cwd(REPOSITORY):
        if local["git"]("status", "--porcelain").strip():
            sys.exit("the working tree has changes: a release is built from a commit")
        build(targets, output)

    dist = REPOSITORY / "target/dist" / f"v{version}"
    shutil.rmtree(dist, ignore_errors=True)
    dist.mkdir(parents=True)
    (dist / "notes.md").write_text(notes)
    sums = []
    for target in sorted(targets):
        name = f"hx-v{version}-{target}"
        archive = dist / f"{name}.tar.gz"
        with tarfile.open(archive, "w:gz") as tar:
            tar.add(output / target / "release/hx", f"{name}/hx", filter=without_owner)
            for document in DOCUMENTS:
                tar.add(REPOSITORY / document, f"{name}/{document}", filter=without_owner)
        line = f"{hashlib.sha256(archive.read_bytes()).hexdigest()}  {archive.name}\n"
        archive.with_name(f"{archive.name}.sha256").write_text(line)
        sums.append(line)
        print(f"  {archive.relative_to(REPOSITORY)}")
    (dist / "SHA256SUMS").write_text("".join(sums))


if __name__ == "__main__":
    main()
