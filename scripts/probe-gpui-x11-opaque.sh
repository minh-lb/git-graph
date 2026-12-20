#!/usr/bin/env bash
# CI experiment, not the packaged binary: test an app with a narrow X11
# visual-selection change on an unchanged Xvfb server.
set -euo pipefail
repo=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
out=$(realpath -m "${1:?pass the probe screenshot path}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/project"
git -C "$repo" archive HEAD | tar -x -C "$work/project"

crate=gpui_platform_linux
version=0.3.0
checksum=661f1ddbc3dd778f083f4bdffc931dfc13ad02c6d4c1b6b434c4b85dbcf12f51
curl -fsSL --retry 3 "https://static.crates.io/crates/$crate/$crate-$version.crate" -o "$work/platform.crate"
printf '%s  %s\n' "$checksum" "$work/platform.crate" | sha256sum -c -
tar -xz -C "$work" -f "$work/platform.crate"
platform="$work/$crate-$version"

python3 - "$platform" "$work/project/desktop-gpui/Cargo.lock" "$checksum" <<'PYTHON'
import pathlib
import sys

platform, lockfile, checksum = sys.argv[1:]
source = pathlib.Path(platform) / "src/linux/x11/window.rs"
text = source.read_text()
before = "        let visual = match visual_set.transparent {"
after = """        let prefer_transparent = client_side_decorations_supported;
        let visual = match if prefer_transparent {
            visual_set.transparent
        } else {
            visual_set.opaque
        } {"""
assert text.count(before) == 1
source.write_text(text.replace(before, after, 1))

lock = pathlib.Path(lockfile)
text = lock.read_text()
entry = 'name = "gpui_platform_linux"\nversion = "0.3.0"\n'
registry = 'source = "registry+https://github.com/rust-lang/crates.io-index"\n'
digest = f'checksum = "{checksum}"\n'
assert text.count(entry + registry + digest) == 1
lock.write_text(text.replace(entry + registry + digest, entry, 1))
PYTHON

cargo +stable --config "patch.crates-io.gpui_platform_linux.path='$platform'" \
    build --locked --offline --release --manifest-path "$work/project/desktop-gpui/Cargo.toml" \
    --target-dir "$repo/desktop-gpui/target"
xvfb-run -a -s '-screen 0 1366x900x24 -nolisten tcp' \
    bash "$repo/scripts/smoke-gpui-linux.sh" "$repo/desktop-gpui/target/release/git-graph-gpui" "$out"
