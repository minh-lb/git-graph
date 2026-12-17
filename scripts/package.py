#!/usr/bin/env python3
"""Build a private acceptance archive around an already-built native binary."""
import argparse
import hashlib
import json
import pathlib
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile

TARGETS = {
    "x86_64-unknown-linux-gnu": ("Linux", {"x86_64"}, ("ELF", "x86-64")),
    "aarch64-unknown-linux-gnu": ("Linux", {"aarch64", "arm64"}, ("ELF", "aarch64")),
    "x86_64-apple-darwin": ("Darwin", {"x86_64"}, ("Mach-O", "x86_64")),
    "aarch64-apple-darwin": ("Darwin", {"arm64", "aarch64"}, ("Mach-O", "arm64")),
}


def output(*args):
    return subprocess.check_output(args, text=True, timeout=20).strip()


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--binary", required=True, type=lambda path: pathlib.Path(path).resolve())
    cli.add_argument("--target", required=True, choices=TARGETS)
    cli.add_argument("--source", required=True)
    cli.add_argument("--output", required=True, type=pathlib.Path)
    opts = cli.parse_args()
    host, arches, file_markers = TARGETS[opts.target]
    if platform.system() != host or platform.machine() not in arches:
        cli.error("the package must be verified on its native OS and architecture")
    if not re.fullmatch(r"[0-9a-f]{40}", opts.source):
        cli.error("source must be a full Git commit SHA")
    file_type = output("file", "-b", opts.binary)
    if not all(marker in file_type for marker in file_markers):
        cli.error(f"binary does not match {opts.target}: {file_type}")
    git = output("git", "--version")
    number = re.search(r"(\d+)\.(\d+)", git)
    if not number or tuple(map(int, number.groups())) < (2, 43):
        cli.error(f"tests require Git 2.43 or newer, found {git}")
    version = output(opts.binary, "--version")
    if not re.fullmatch(r"git-graph \d+\.\d+\.\d+", version):
        cli.error(f"unexpected version text: {version}")

    root = pathlib.Path(__file__).resolve().parents[1]
    opts.output.mkdir(parents=True, exist_ok=True)
    archive = opts.output / f"git-graph-v{version.split()[-1]}-{opts.target}.tar.gz"
    manifest = {
        "source": opts.source,
        "target": opts.target,
        "version": version,
        "git": git,
        "platform": platform.platform(),
        "system": platform.mac_ver()[0] if host == "Darwin" else platform.freedesktop_os_release()["VERSION_ID"],
        "architecture": platform.machine(),
        "binary_type": file_type,
        "binary_sha256": sha256(opts.binary),
        "rust": output("rustc", "--version"),
    }
    with tempfile.TemporaryDirectory(prefix="git-graph-package-") as temp:
        scratch = pathlib.Path(temp)
        manifest_file = scratch / "BUILD.json"
        manifest_file.write_text(json.dumps(manifest, indent=2) + "\n")
        entries = {
            "git-graph": opts.binary,
            "INSTALL.md": root / "docs/install.md",
            "BUILD.json": manifest_file,
        }
        with tarfile.open(archive, "w:gz") as bundle:
            for name, path in entries.items():
                bundle.add(path, arcname=name, recursive=False)
        digest = sha256(archive)
        checksum_file = opts.output / "SHA256SUMS"
        checksum_file.write_text(f"{digest}  {archive.name}\n")
        expected, _ = checksum_file.read_text().split()
        if expected != sha256(archive):
            raise RuntimeError("archive checksum did not match")

        # Install to an isolated prefix. Never consult or overwrite anything in PATH.
        installed = scratch / "install"
        installed.mkdir()
        with tarfile.open(archive, "r:gz") as bundle:
            members = bundle.getmembers()
            if [item.name for item in members] != list(entries) or not all(item.isfile() for item in members):
                raise RuntimeError("unexpected archive contents")
            for item in members:
                with bundle.extractfile(item) as source, (installed / item.name).open("wb") as destination:
                    shutil.copyfileobj(source, destination)
                (installed / item.name).chmod(item.mode)
        clone = installed / "git-graph"
        if sha256(clone) != manifest["binary_sha256"]:
            raise RuntimeError("installed binary checksum did not match")
        if output(clone, "--version") != version or "Usage: git-graph" not in output(clone, "--help"):
            raise RuntimeError("installed binary could not start")
        fixture = scratch / "repo"
        fixture.mkdir()
        subprocess.run(["git", "init", "-q", "-b", "main", fixture], check=True)
        subprocess.run(["git", "-C", fixture, "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
                        "commit", "-q", "--allow-empty", "--no-gpg-sign", "-m", "Archive smoke"], check=True)
        history = output(clone, "--plain", "--ascii", "--path", fixture)
        if not history.startswith("* ") or "Archive smoke" not in history:
            raise RuntimeError("installed binary did not read the fixture")
        subprocess.run([sys.executable, root / "tests/pty/terminal.py", clone], check=True, timeout=60)
        clone.unlink()
        if clone.exists() or not (installed / "INSTALL.md").exists():
            raise RuntimeError("uninstall did not remove only the installed executable")
    print(json.dumps(manifest, indent=2))
    print(f"Verified {archive.name}: {digest}")


if __name__ == "__main__":
    main()
