#!/usr/bin/env bash
# Check a mounted candidate's app bundle in the native macOS GUI session.
set -euo pipefail
package=${1:?pass the GPUI candidate DMG}
hdiutil verify "$package"
work=$(mktemp -d)
mount="$work/mount"
pid=''
mounted=0
stop_app() {
    if [[ -n $pid ]]; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
        pid=''
    fi
}
cleanup() {
    stop_app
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

repo="$work/GPUI macOS fixture"
git init -q -b main "$repo"
# Launch through an alias to exercise the path mismatch seen with /var and /private/var.
repo_alias="$work/Repository alias"
ln -s "$repo" "$repo_alias"
printf 'macOS package fixture\n' >"$repo/fixture.txt"
git -C "$repo" add fixture.txt
git -C "$repo" -c user.name=Smoke -c user.email=smoke@example.invalid commit -qm "macOS package fixture"
head=$(git -C "$repo" rev-parse HEAD)
git -C "$repo" update-ref refs/remotes/origin/package-preview "$head"
printf 'Local uncommitted edit\n' >>"$repo/fixture.txt"
cp "$repo/fixture.txt" "$work/working-before"
git -C "$repo" show :fixture.txt >"$work/index-before"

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
state="$work/home/Library/Application Support/git-graph/workspace.json"
missing="$work/Recently moved repository"
cat >"$work/check-state.py" <<'PYTHON'
import json
import os
import sys

path, repo, missing, mode = sys.argv[1:]
repo, missing = map(os.path.realpath, (repo, missing))
with open(path, encoding="utf-8") as file:
    state = json.load(file)
recent = state["recent"]
if mode == "seed":
    assert recent[0]["path"] == repo and recent[0]["worktree"]
    recent[0].update(origin=True, branch=["remote", "origin/package-preview"])
    # A different entry at the top ensures the next run must rewrite the workspace.
    recent.insert(0, dict(path=missing, pinned=False, worktree=None, origin=False, branch=None))
    with open(path, "w", encoding="utf-8") as file:
        json.dump(state, file)
else:
    expected_branch = ["remote", "origin/package-preview"] if mode == "restore" else None
    if (
        not recent
        or recent[0]["path"] != repo
        or not recent[0]["worktree"]
        or recent[0]["origin"] != (mode != "initial")
        or recent[0]["branch"] != expected_branch
        or (mode != "initial" and missing not in {entry["path"] for entry in recent})
    ):
        sys.exit(1)
PYTHON

check_app() {
    local mode=$1 deadline launch_path=$repo
    if [[ $mode != initial ]]; then
        launch_path=$repo_alias
    fi
    HOME="$work/home" "$binary" "$launch_path" >"$work/app.log" 2>&1 &
    pid=$!
    deadline=$((SECONDS + 30))
    while (( SECONDS < deadline )) && kill -0 "$pid" 2>/dev/null; do
        if [[ -s $state ]] && python3 "$work/check-state.py" "$state" "$repo" "$missing" "$mode" &&
            "$work/check-window" "$pid"; then
            stop_app
            return 0
        fi
        sleep 0.25
    done
    cat "$work/app.log" >&2
    if [[ -s $state ]]; then
        cat "$state" >&2
        printf '\n' >&2
    fi
    echo "The GPUI candidate did not open the expected macOS repository window and state ($mode)." >&2
    return 1
}

check_app initial
echo "Installed app opened the disposable repository and owned a visible native macOS window."
python3 "$work/check-state.py" "$state" "$repo" "$missing" seed
check_app restore
git -C "$repo" update-ref -d refs/remotes/origin/package-preview "$head"
check_app fallback
test "$(git -C "$repo" rev-parse HEAD)" = "$head"
git -C "$repo" show :fixture.txt | cmp - "$work/index-before"
cmp "$repo/fixture.txt" "$work/working-before"
echo "Installed app restored cached origin branch scope and fell back after the ref disappeared; HEAD, index content, and local edits were unchanged."
