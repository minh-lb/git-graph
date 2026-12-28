#!/usr/bin/env python3
"""Collect upstream license and attribution files for the locked runtime graph."""
import argparse
import hashlib
import json
import shutil
import subprocess
import sys
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("manifest", type=Path)
parser.add_argument("out", type=Path)
parser.add_argument("--strict", action="store_true", help="refuse incomplete public distribution notices")
args = parser.parse_args()
manifest, out = args.manifest, args.out
fallbacks = Path(__file__).resolve().with_name("gpui-notices-fallback")
host = next(
    line.removeprefix("host: ")
    for line in subprocess.check_output(["rustc", "-vV"], text=True).splitlines()
    if line.startswith("host: ")
)
metadata = json.loads(subprocess.check_output([
    "cargo", "metadata", "--locked", "--offline", "--format-version", "1",
    "--manifest-path", str(manifest), "--filter-platform", host,
]))
packages = {pkg["id"]: pkg for pkg in metadata["packages"]}
nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
seen = set()
queue = [metadata["resolve"]["root"]]
while queue:
    pkg_id = queue.pop()
    if pkg_id in seen:
        continue
    seen.add(pkg_id)
    for dep in nodes[pkg_id]["deps"]:
        if any(kind["kind"] is None for kind in dep["dep_kinds"]):
            queue.append(dep["pkg"])
out.mkdir(parents=True, exist_ok=False)
lines = [f"Locked Cargo runtime dependency notices ({host})", ""]
prefixes = ("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE")
missing = []
for pkg_id in sorted(seen, key=lambda i: (packages[i]["name"], packages[i]["version"], i)):
    pkg = packages[pkg_id]
    # Project sources themselves are not third-party. Local patched GPUI is.
    if pkg["source"] is None and pkg["name"] in {"git-graph", "git-graph-gpui"}:
        continue
    crate = Path(pkg["manifest_path"]).parent
    entry = out / f'{pkg["name"]}-{pkg["version"]}'
    files = {p for p in crate.iterdir() if p.name.upper().startswith(prefixes)}
    if pkg.get("license_file"):
        files.add(crate / pkg["license_file"])
    copied = []
    for p in sorted(files):
        paths = [p] if p.is_file() else list(p.rglob("*"))
        for src in sorted(paths):
            if not src.is_file() or not src.resolve().is_relative_to(crate.resolve()):
                continue
            relative = src.relative_to(crate)
            target = entry / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(src, target)
            copied.append(str(relative))
    license_name = pkg.get("license") or "no SPDX expression"
    supplement = fallbacks / entry.name
    # A crate can supply an asset notice but omit the code license.
    if supplement.is_dir():
        provenance = supplement / "PROVENANCE.json"
        sources = json.loads(provenance.read_text(encoding="utf-8"))
        if not sources["files"]:
            sys.exit(f"Empty fallback manifest for {pkg_id}")
        entry.mkdir(parents=True, exist_ok=True)
        for filename, source in sorted(sources["files"].items()):
            if Path(filename).name != filename or filename in {".", ".."}:
                sys.exit(f"Invalid fallback name for {pkg_id}: {filename}")
            src = supplement / filename
            if hashlib.sha256(src.read_bytes()).hexdigest() != source["sha256"]:
                sys.exit(f"Fallback file failed checksum for {pkg_id}: {filename}")
            target = entry / filename
            if target.exists() and target.read_bytes() != src.read_bytes():
                sys.exit(f"Fallback conflicts with packaged notice for {pkg_id}: {filename}")
            if not target.exists():
                shutil.copyfile(src, target)
                copied.append(filename)
        shutil.copyfile(provenance, entry / provenance.name)
        copied.append(provenance.name)
    if not copied:
        missing.append(pkg_id)
        if license_name == "no SPDX expression":
            sys.exit(f'Missing source terms and license files for {pkg_id}')
    if pkg["name"] == "option-ext" and license_name == "MPL-2.0":
        # Distribute corresponding unmodified source alongside the executable.
        source = fallbacks / f'{entry.name}.crate'
        expected = "04744f49eae99ab78e0d5c0b603ab218f515ea8cfe5a456d7629ad883a3b6e7d"
        if entry.name != "option-ext-0.2.0" or not source.is_file():
            missing.append(f"{pkg_id}: corresponding MPL source")
        elif hashlib.sha256(source.read_bytes()).hexdigest() != expected:
            sys.exit("option-ext source archive failed checksum")
        else:
            entry.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, entry / source.name)
            copied.append(source.name)
    lines.extend([f'{entry.name}: {license_name}', f'  Source: {pkg["source"] or "vendored source"}',
                  "  Files: " + (", ".join(copied) if copied else "none supplied in crate")])
if args.strict and missing:
    sys.exit("Public distribution notices incomplete:\n" + "\n".join(missing))
(out / "INDEX.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
