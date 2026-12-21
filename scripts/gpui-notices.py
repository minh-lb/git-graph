#!/usr/bin/env python3
"""Collect upstream license and attribution files for the locked runtime graph."""
import json
import shutil
import subprocess
import sys
from pathlib import Path

manifest, out = map(Path, sys.argv[1:])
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
    if not copied and license_name == "no SPDX expression":
        sys.exit(f'Missing source terms and license files for {pkg_id}')
    lines.extend([f'{entry.name}: {license_name}', f'  Source: {pkg["source"] or "vendored source"}',
                  "  Files: " + (", ".join(copied) if copied else "none supplied in crate")])
(out / "INDEX.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
