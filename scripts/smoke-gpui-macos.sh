#!/usr/bin/env bash
# Check a mounted candidate's app bundle in the native macOS GUI session.
set -euo pipefail
package=${1:?pass the GPUI candidate DMG}
hdiutil verify "$package"
work=$(mktemp -d)
mount="$work/mount"
pid=''
mounted=0
cleanup() {
    if [[ -n $pid ]]; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
    fi
    if (( mounted )); then
        hdiutil detach "$mount" || { echo "Could not detach the test disk image." >&2; return; }
    fi
    rm -rf "$work"
}
trap cleanup EXIT
mkdir "$mount"
hdiutil attach -readonly -nobrowse -mountpoint "$mount" "$package"
mounted=1
mkdir "$work/Applications" "$work/home"
app="$work/Applications/Git Graph GPUI Preview.app"
ditto "$mount/Git Graph GPUI Preview.app" "$app"
test "$(readlink "$mount/Applications")" = /Applications
plutil -lint "$app/Contents/Info.plist"
codesign --verify --deep --strict "$app"
binary="$app/Contents/MacOS/git-graph-gpui"
lipo "$binary" -verify_arch "$(uname -m)"

repo="$work/gpui-macos-fixture"
git init -q -b main "$repo"
printf 'macOS package fixture\n' >"$repo/fixture.txt"
git -C "$repo" add fixture.txt
git -C "$repo" -c user.name=Smoke -c user.email=smoke@example.invalid commit -qm "macOS package fixture"

cat >"$work/window.swift" <<'SWIFT'
import CoreGraphics
import Foundation

guard CommandLine.arguments.count == 2,
      let pid = Int(CommandLine.arguments[1]),
      let entries = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements],
                                               kCGNullWindowID) as? [[String: Any]] else {
    exit(1)
}
let visibleWindow = entries.contains { entry in
    guard entry[kCGWindowOwnerPID as String] as? Int == pid,
          entry[kCGWindowLayer as String] as? Int == 0,
          let bounds = entry[kCGWindowBounds as String] as? [String: Any],
          let width = bounds["Width"] as? NSNumber,
          let height = bounds["Height"] as? NSNumber else { return false }
    return width.intValue >= 400 && height.intValue >= 250
}
exit(visibleWindow ? 0 : 1)
SWIFT
xcrun swiftc "$work/window.swift" -o "$work/check-window"
HOME="$work/home" "$binary" "$repo" >"$work/app.log" 2>&1 &
pid=$!
state="$work/home/Library/Application Support/git-graph/workspace.json"
deadline=$((SECONDS + 30))
while (( SECONDS < deadline )) && kill -0 "$pid" 2>/dev/null; do
    if [[ -s $state ]] && "$work/check-window" "$pid"; then
        python3 - "$state" "$repo" <<'PYTHON'
import json
import os
import sys
with open(sys.argv[1], encoding="utf-8") as file:
    assert json.load(file)["recent"][0]["path"] == os.path.realpath(sys.argv[2])
PYTHON
        echo "Installed app opened the disposable repository and owned a visible native macOS window."
        exit 0
    fi
    sleep 0.25
done
cat "$work/app.log" >&2
echo "The GPUI candidate did not open a visible macOS repository window." >&2
exit 1
