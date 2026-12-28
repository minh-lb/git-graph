#!/usr/bin/env bash
# Check a mounted candidate's app bundle in the native macOS GUI session.
set -euo pipefail
package=${1:?pass the GPUI candidate DMG}
previous_package=${2:-}
bundle_name=${GPUI_APP_NAME:-Git Graph GPUI Preview}
bundle_id=${GPUI_BUNDLE_ID:-io.github.minh-lb.git-graph.gpui}
hdiutil verify "$package"
work=$(mktemp -d)
mount="$work/mount"
previous_mount="$work/previous-mount"
previous_mounted=0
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
    if (( previous_mounted )); then
        hdiutil detach "$previous_mount" || { echo "Could not detach the previous disk image." >&2; return; }
    fi
    rm -rf "$work"
}
trap cleanup EXIT
mkdir "$mount"
hdiutil attach -readonly -nobrowse -mountpoint "$mount" "$package"
mounted=1
mkdir "$work/Applications" "$work/home"
app="$work/Applications/$bundle_name.app"
if [[ -n $previous_package ]]; then
    mkdir "$previous_mount"
    hdiutil attach -readonly -nobrowse -mountpoint "$previous_mount" "$previous_package"
    previous_mounted=1
    ditto "$previous_mount/$bundle_name.app" "$app"
    old_plist="$app/Contents/Info.plist"
    test "$(plutil -extract CFBundleIdentifier raw "$old_plist")" = "$bundle_id"
    old_binary=$(plutil -extract CFBundleExecutable raw "$old_plist")
    [[ $old_binary != git-graph-gpui && -x "$app/Contents/MacOS/$old_binary" ]]
    # Replace the entire bundle at the same path, as in a Finder upgrade.
    mv "$app" "$work/previous.app"
fi
ditto "$mount/$bundle_name.app" "$app"
if [[ -n $previous_package ]]; then
    test ! -e "$app/Contents/MacOS/$old_binary"
    echo "Replaced the previous installed macOS app at the same path without retaining its executable."
fi
test "$(readlink "$mount/Applications")" = /Applications
plutil -lint "$app/Contents/Info.plist"
test "$(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist")" = "$bundle_id"
test -s "$app/Contents/Resources/third-party/INDEX.txt"
codesign --verify --deep --strict "$app"
binary="$app/Contents/MacOS/git-graph-gpui"
lipo "$binary" -verify_arch "$(uname -m)"
printf 'Candidate declares macOS minimum: %s\n' \
    "$(plutil -extract LSMinimumSystemVersion raw "$app/Contents/Info.plist")"
xcrun vtool -show-build "$binary"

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
import AppKit
import CoreGraphics
import Foundation
import Vision

guard CommandLine.arguments.count >= 2,
      let pid = Int(CommandLine.arguments[1]),
      let entries = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements],
                                               kCGNullWindowID) as? [[String: Any]] else {
    exit(1)
}
let visibleWindow = entries.first { entry in
    guard entry[kCGWindowOwnerPID as String] as? Int == pid,
          entry[kCGWindowLayer as String] as? Int == 0,
          let bounds = entry[kCGWindowBounds as String] as? [String: Any],
          let width = bounds["Width"] as? NSNumber,
          let height = bounds["Height"] as? NSNumber else { return false }
    return width.intValue >= 400 && height.intValue >= 250
}
guard let window = visibleWindow else { exit(1) }
if CommandLine.arguments.count == 2 { exit(0) }
guard CGPreflightScreenCaptureAccess(), CGPreflightPostEventAccess(),
      let number = window[kCGWindowNumber as String] as? NSNumber,
      let bounds = window[kCGWindowBounds as String] as? [String: Any],
      let x = (bounds["X"] as? NSNumber)?.doubleValue,
      let y = (bounds["Y"] as? NSNumber)?.doubleValue,
      let width = (bounds["Width"] as? NSNumber)?.doubleValue,
      let height = (bounds["Height"] as? NSNumber)?.doubleValue else {
    print("Missing authorized window capture or input.")
    exit(2)
}
let png = URL(fileURLWithPath: CommandLine.arguments[2])

var lastRecognized = [String]()
func locate(_ label: String) -> CGPoint? {
    let expires = Date().addingTimeInterval(20)
    while Date() < expires {
        let capture = Process()
        capture.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
        capture.arguments = ["-x", "-o", "-l\(number.intValue)", png.path]
        try? FileManager.default.removeItem(at: png)
        do {
            try capture.run()
            capture.waitUntilExit()
            if capture.terminationStatus == 0 {
                let request = VNRecognizeTextRequest()
                request.recognitionLevel = .accurate
                try VNImageRequestHandler(url: png, options: [:]).perform([request])
                lastRecognized = (request.results ?? []).compactMap { $0.topCandidates(1).first?.string }
                for candidate in request.results ?? [] {
                    guard let text = candidate.topCandidates(1).first,
                          let range = text.string.range(of: label, options: .caseInsensitive),
                          let region = try? text.boundingBox(for: range) else { continue }
                    let box = region.boundingBox
                    return CGPoint(x: x + box.midX * width, y: y + (1 - box.midY) * height)
                }
            }
        } catch { }
        Thread.sleep(forTimeInterval: 0.3)
    }
    return nil
}

// The hosted runner owns this disposable GUI session. Focus only its fixture app.
guard let app = NSRunningApplication(processIdentifier: pid_t(pid)) else { exit(3) }
let activationRequested = app.activate(options: [])
let focusDeadline = Date().addingTimeInterval(5)
while !app.isActive && !app.isTerminated && Date() < focusDeadline {
    // AppKit refreshes NSRunningApplication's changing properties on main run-loop turns.
    RunLoop.main.run(until: Date().addingTimeInterval(0.1))
}
guard app.isActive && !app.isTerminated else {
    let foregroundPID = NSWorkspace.shared.frontmostApplication?.processIdentifier ?? -1
    print("The installed fixture app could not become active (activation requested: \(activationRequested), fixture PID: \(pid), foreground PID: \(foregroundPID), terminated: \(app.isTerminated)).")
    exit(3)
}
func click(_ label: String) {
    guard let point = locate(label), app.isActive,
          let move = CGEvent(mouseEventSource: nil, mouseType: .mouseMoved,
                             mouseCursorPosition: point, mouseButton: .left),
          let down = CGEvent(mouseEventSource: nil, mouseType: .leftMouseDown,
                             mouseCursorPosition: point, mouseButton: .left),
          let up = CGEvent(mouseEventSource: nil, mouseType: .leftMouseUp,
                           mouseCursorPosition: point, mouseButton: .left) else {
        print("Could not find native control: \(label)")
        print("Recognized window text: \(lastRecognized.joined(separator: " | "))")
        exit(3)
    }
    print("Clicking native control \(label) at \(point)")
    // A normal HID movement updates AppKit's mouse location, unlike target-PID events.
    move.post(tap: .cghidEventTap)
    Thread.sleep(forTimeInterval: 0.15)
    guard app.isActive else { exit(3) }
    down.post(tap: .cghidEventTap)
    Thread.sleep(forTimeInterval: 0.10)
    up.post(tap: .cghidEventTap)
    Thread.sleep(forTimeInterval: 0.20)
}
let mode = CommandLine.arguments.count > 3 ? CommandLine.arguments[3] : "review"
switch mode {
case "commit":
    click("Working Changes")
    click("Commit message")
    let message = Array("Native fixture commit".utf16)
    guard app.isActive,
          let down = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: true),
          let up = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: false) else { exit(5) }
    message.withUnsafeBufferPointer { text in
        if let address = text.baseAddress {
            down.keyboardSetUnicodeString(stringLength: text.count, unicodeString: address)
        }
    }
    down.post(tap: .cghidEventTap)
    up.post(tap: .cghidEventTap)
    guard locate("Native fixture commit") != nil else {
        print("The commit message did not appear in the app.")
        exit(5)
    }
    click("Commit staged changes")
    exit(0)
case "commit-finished":
    guard locate("Committed ") != nil,
          lastRecognized.contains(where: { $0.hasPrefix("Committed ") }) else {
        print("Native commit did not report completion. Window: \(lastRecognized.joined(separator: " | "))")
        exit(5)
    }
    exit(0)
case "fetch":
    click("Fetch origin")
    exit(0)
case "pull":
    click("Sync status")
    click("Pull (FF only)")
    guard locate("Pull complete") != nil else {
        print("Native Pull did not report completion. Window: \(lastRecognized.joined(separator: " | "))")
        exit(5)
    }
    exit(0)
case "push":
    click("Sync status")
    click("Push to")
    exit(0)
case "review":
    break
default:
    exit(5)
}

click("Working Changes")
click("fixture.txt")
guard locate("Local uncommitted edit") != nil else {
    print("The installed app did not display the expected unstaged diff.")
    print("Recognized window text: \(lastRecognized.joined(separator: " | "))")
    exit(4)
}
print("Installed macOS app opened Working Changes and displayed the expected unstaged diff.")
click("Stage file")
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
            if [[ $mode == initial ]]; then
                "$work/check-window" "$pid" "$work/diff.png" || return 1
                local stage_deadline=$((SECONDS + 15))
                until git -C "$repo" show :fixture.txt | cmp -s - "$work/working-before"; do
                    if (( SECONDS >= stage_deadline )) || ! kill -0 "$pid" 2>/dev/null; then
                        echo "Stage file did not put the expected bytes in the Git index." >&2
                        return 1
                    fi
                    sleep 0.25
                done
                test "$(git -C "$repo" rev-parse HEAD)" = "$head" || return 1
                cmp "$repo/fixture.txt" "$work/working-before" || return 1
                echo "Installed macOS app staged the expected content without changing HEAD or the working file."
            fi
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
# Reset only this disposable fixture after verifying the real index write.
git -C "$repo" restore --staged -- fixture.txt
echo "Installed app opened the disposable repository and owned a visible native macOS window."
python3 "$work/check-state.py" "$state" "$repo" "$missing" seed
check_app restore
git -C "$repo" update-ref -d refs/remotes/origin/package-preview "$head"
check_app fallback
test "$(git -C "$repo" rev-parse HEAD)" = "$head"
git -C "$repo" show :fixture.txt | cmp - "$work/index-before"
cmp "$repo/fixture.txt" "$work/working-before"
echo "Installed app restored cached origin branch scope and fell back after the ref disappeared; HEAD, index content, and local edits were unchanged."

# Continue with this disposable checkout and a bare local origin.
git -C "$repo" config user.name Smoke
git -C "$repo" config user.email smoke@example.invalid
git -C "$repo" config commit.gpgsign false
origin="$work/origin.git"
peer="$work/peer"
git init -q --bare -b main "$origin"
git -C "$repo" remote add origin "$origin"
git -C "$repo" push -q -u origin main
git clone -q "$origin" "$peer"

start_journey() {
    HOME="$work/home" "$binary" "$repo" >"$work/app.log" 2>&1 &
    pid=$!
    local deadline=$((SECONDS + 30))
    until "$work/check-window" "$pid"; do
        if (( SECONDS >= deadline )) || ! kill -0 "$pid" 2>/dev/null; then
            cat "$work/app.log" >&2
            echo "The fixture app did not open for $1." >&2
            return 1
        fi
        sleep 0.25
    done
    "$work/check-window" "$pid" "$work/$1.png" "$1"
}

wait_ref() {
    local directory=$1 name=$2 expected=$3 deadline=$((SECONDS + 20))
    until [[ $(git -C "$directory" rev-parse "$name" 2>/dev/null) == "$expected" ]]; do
        if (( SECONDS >= deadline )) || ! kill -0 "$pid" 2>/dev/null; then
            cat "$work/app.log" >&2
            echo "The GUI did not update $name to the expected fixture commit." >&2
            return 1
        fi
        sleep 0.25
    done
}

git -C "$repo" add -- fixture.txt
printf 'Not staged\n' >"$repo/keep.txt"
# HEAD changes before the post-commit hook returns and the app releases its
# real index lock. Deliberately hold the hook until the test observes HEAD;
# never terminate a working Git transaction or remove an existing lock.
git -C "$repo" config core.hooksPath "$repo/.git/hooks"
cat >"$repo/.git/hooks/post-commit" <<'HOOK'
#!/bin/sh
touch .git/gpui-hook-entered
remaining=300
while [ ! -f .git/gpui-hook-release ] && [ "$remaining" -gt 0 ]; do
    sleep 0.1
    remaining=$((remaining - 1))
done
test -f .git/gpui-hook-release || exit 1
touch .git/gpui-hook-finished
HOOK
chmod +x "$repo/.git/hooks/post-commit"
start_journey commit
deadline=$((SECONDS + 20))
until [[ $(git -C "$repo" log -1 --format=%s) == "Native fixture commit" && -f "$repo/.git/gpui-hook-entered" ]]; do
    (( SECONDS < deadline )) && kill -0 "$pid" 2>/dev/null || { cat "$work/app.log" >&2; exit 1; }
    sleep 0.25
done
# A visible new HEAD is not a finished commit. Check that the real index is
# still protected, release the fixture hook, then wait for the app to finish.
test -f "$repo/.git/index.lock"
test ! -e "$repo/.git/gpui-hook-finished"
touch "$repo/.git/gpui-hook-release"
"$work/check-window" "$pid" "$work/commit-finished.png" commit-finished
test -f "$repo/.git/gpui-hook-finished"
test ! -e "$repo/.git/index.lock"
rm "$repo/.git/hooks/post-commit"
local_tip=$(git -C "$repo" rev-parse HEAD)
test "$(git -C "$repo" rev-parse HEAD^)" = "$head"
test "$(git -C "$repo" diff-tree --no-commit-id --name-only -r HEAD)" = fixture.txt
git -C "$repo" show HEAD:fixture.txt | cmp - "$work/working-before"
printf 'Not staged\n' | cmp - "$repo/keep.txt"
git -C "$repo" diff --cached --quiet
test "$(git -C "$origin" rev-parse main)" = "$head"
stop_app
rm "$repo/keep.txt"
echo "Installed macOS app committed exactly the staged content and did not push."

start_journey push
wait_ref "$origin" main "$local_tip"
stop_app
git -C "$peer" pull -q --ff-only
printf 'Remote fixture update\n' >"$peer/remote.txt"
git -C "$peer" add -- remote.txt
git -C "$peer" -c user.name=Smoke -c user.email=smoke@example.invalid -c commit.gpgsign=false commit -qm "Remote fixture update"
git -C "$peer" push -q origin main
remote_tip=$(git -C "$peer" rev-parse HEAD)

start_journey fetch
wait_ref "$repo" refs/remotes/origin/main "$remote_tip"
test "$(git -C "$repo" rev-parse HEAD)" = "$local_tip"
test ! -e "$repo/remote.txt"
stop_app

test ! -e "$repo/.git/index.lock"
start_journey pull
wait_ref "$repo" HEAD "$remote_tip"
cmp "$repo/remote.txt" "$peer/remote.txt"
test -z "$(git -C "$repo" status --porcelain)"
stop_app
echo "Installed macOS app pushed the local commit, fetched without changing HEAD, and fast-forwarded to the remote commit."

# Exercise import in a clean home; opening a repository is not needed to import shortcuts.
legacy_home="$work/legacy-home"
legacy_catalog="$legacy_home/Library/Application Support/io.github.minh-lb.git-graph/recent-repositories.json"
legacy_state="$legacy_home/Library/Application Support/git-graph/workspace.json"
python3 - "$legacy_catalog" "$repo" <<'PYTHON'
import json
import os
import sys
from pathlib import Path

path, repo = sys.argv[1:]
file = Path(path)
file.parent.mkdir(parents=True)
file.write_text(json.dumps({"entries": [{"path": os.path.realpath(repo), "pinned": True}]}))
PYTHON
cp "$legacy_catalog" "$work/legacy-before"
HOME="$legacy_home" "$binary" >"$work/app.log" 2>&1 &
pid=$!
deadline=$((SECONDS + 30))
until [[ -s $legacy_state ]] && "$work/check-window" "$pid"; do
    if (( SECONDS >= deadline )) || ! kill -0 "$pid" 2>/dev/null; then
        cat "$work/app.log" >&2
        echo "The installed app did not import the old Recent catalog." >&2
        exit 1
    fi
    sleep 0.25
done
python3 - "$legacy_state" "$repo" <<'PYTHON'
import json
import os
import sys

with open(sys.argv[1], encoding="utf-8") as file:
    state = json.load(file)
assert state["legacy_catalog_imported"]
(shortcut,) = state["recent"]
assert shortcut["path"] == os.path.realpath(sys.argv[2])
assert shortcut["pinned"] is True
assert shortcut["worktree"] is None and shortcut["branch"] is None
PYTHON
cmp "$legacy_catalog" "$work/legacy-before"
stop_app
echo "Installed macOS app imported the pinned Tauri shortcut without modifying the old catalog."

if [[ -n ${GPUI_TEST_SCREENSHOT:-} ]]; then
    test -s "$work/diff.png"
    cp -- "$work/diff.png" "$GPUI_TEST_SCREENSHOT"
fi
