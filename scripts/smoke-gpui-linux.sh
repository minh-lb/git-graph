#!/usr/bin/env bash
# Run inside Xvfb against the actual GPUI executable, not Tauri or a mock.
set -euo pipefail

app=${1:?pass the GPUI executable}
screenshot=${2:?pass a path for the screenshot}
theme=${3:-dark}
journey=${4:-launch}
locale=en
ocr_language=eng
if [[ $journey == vietnamese ]]; then
    locale=vi
    ocr_language=eng+vie
fi
script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
case "$theme" in
    dark) color=141920 ;;
    light) color=F7F9FB ;;
    *) echo "Unknown test theme: $theme" >&2; exit 2 ;;
esac
work=$(mktemp -d)
export XDG_CONFIG_HOME="$work/config" XDG_STATE_HOME="$work/state" XDG_DATA_HOME="$work/data" XDG_CACHE_HOME="$work/cache"
export XDG_RUNTIME_DIR="$work/runtime" LIBGL_ALWAYS_SOFTWARE=1
unset WAYLAND_DISPLAY
mkdir -m 0700 "$XDG_RUNTIME_DIR"
cleanup() {
    if [[ -n ${pid:-} ]]; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
    fi
    rm -rf "$work"
}
trap cleanup EXIT

repo="$work/gpui-smoke-repo"
git init --quiet -b main "$repo"
git -C "$repo" config user.name "GPUI smoke"
git -C "$repo" config user.email "gpui-smoke@example.invalid"
commits=12
[[ $journey != resume ]] || commits=80
for ((n=1; n<=commits; n++)); do
    printf 'Fixture change %s\n' "$n" >>"$repo/history.txt"
    git -C "$repo" add history.txt
    if [[ $journey == review && $n == 4 ]]; then
        printf 'Search verified marker\n' >"$repo/review-proof.txt"
        git -C "$repo" add review-proof.txt
    fi
    subject="Fixture commit $n"
    if [[ $journey == resume && $n == 6 ]]; then
        subject="Viewport resume marker"
        printf 'Resume fixture\n' >"$repo/resume-proof.txt"
        git -C "$repo" add resume-proof.txt
    fi
    git -C "$repo" commit --quiet -m "$subject"
done
git -C "$repo" branch topic HEAD~4
git -C "$repo" tag v0.0.1 HEAD~8
if [[ $journey == review ]]; then
    printf 'Stage candidate alpha\nLeave candidate beta\n' >>"$repo/history.txt"
elif [[ $journey == workflows ]]; then
    origin="$work/origin.git"
    git init --quiet --bare -b main "$origin"
    git -C "$repo" remote add origin "$origin"
    git -C "$repo" push --quiet -u origin main
    git -C "$repo" branch gone
    git -C "$repo" push --quiet -u origin gone
    git -C "$origin" update-ref -d refs/heads/gone
    git -C "$origin" update-ref refs/heads/fetch-fixture "$(git -C "$repo" rev-parse HEAD)"
    git -C "$repo" rev-parse HEAD >"$work/head-before"
elif [[ $journey == conflict ]]; then
    printf 'Common base\n' >"$repo/conflict-note.txt"
    git -C "$repo" add conflict-note.txt
    git -C "$repo" commit --quiet -m "Conflict fixture"
    git -C "$repo" switch -qc conflict-side
    printf 'From side\n' >"$repo/conflict-note.txt"
    git -C "$repo" commit --quiet -am "Side edit"
    git -C "$repo" switch -q main
    printf 'From main\n' >"$repo/conflict-note.txt"
    git -C "$repo" commit --quiet -am "Main edit"
    merge_status=0
    git -C "$repo" merge --no-edit conflict-side >"$work/merge.log" 2>&1 || merge_status=$?
    [[ $merge_status == 1 && $(git -C "$repo" ls-files --unmerged | wc -l) == 3 ]]
    cp "$repo/conflict-note.txt" "$work/conflict-before"
    cp "$repo/.git/index" "$work/index-before"
    git -C "$repo" rev-parse HEAD >"$work/head-before"
fi

mkdir -p "$XDG_STATE_HOME/git-graph"
printf '{"recent":[],"theme":"%s","locale":"%s"}\n' "$theme" "$locale" >"$XDG_STATE_HOME/git-graph/workspace.json"

"$app" "$repo" >"$work/app.log" 2>&1 &
pid=$!
fail() {
    printf '%s\n' "$1" >&2
    {
        echo "GPUI smoke diagnostic: display=${DISPLAY:-unset} pid=$pid"
        echo "Fixture workspace recorded: $([[ -s $XDG_STATE_HOME/git-graph/workspace.json ]] && echo yes || echo no)"
        printf 'Matching windows: %s\n' "${windows:-none}"
        printf 'Image colors: %s\n' "${colors:-unknown}"
        if [[ -s $screenshot ]]; then
            identify "$screenshot" || true
            convert "$screenshot" -depth 8 -format '%c' histogram:info:- |
                grep -i "#$color" || true
        fi
        xwininfo -root -tree || true
        if [[ -n ${window:-} ]]; then
            xprop -id "$window" _NET_WM_PID WM_NAME _NET_WM_NAME || true
            xwininfo -id "$window" | grep -E 'Depth:|Visual:' || true
        fi
        tail -n 60 "$work/app.log"
    } >"${screenshot%.png}-diagnostic.log" 2>&1
    timeout 5 import -window root "${screenshot%.png}-failure-root.png" 2>/dev/null || true
    cat "${screenshot%.png}-diagnostic.log" >&2
    exit 1
}

workspace="$XDG_STATE_HOME/git-graph/workspace.json"
frame="${screenshot%.png}-journey.png"

wait_text() {
    local until=$((SECONDS + 25))
    while (( SECONDS < until )); do
        kill -0 "$pid" 2>/dev/null || return 1
        if import -window "$window" "$frame" 2>/dev/null &&
            convert "$frame" -colorspace gray -auto-level -resize 200% "$work/ocr.png" &&
            tesseract "$work/ocr.png" stdout -l "$ocr_language" --psm 11 tsv >"$work/ocr.tsv" 2>/dev/null &&
            python3 "$script_dir/gpui-smoke-find.py" "$work/ocr.tsv" "$@"; then
            return 0
        fi
        sleep 0.2
    done
    return 1
}

click_text() {
    local label=$1 point x y
    point=$(wait_text "$label") || fail "Did not find '$label' in native window."
    # The OCR helper emits exactly a pair of coordinates relative to the capture.
    read -r x y <<<"$point"
    xdotool mousemove --window "$window" "$x" "$y" click 1
}

review_working_changes() {
    local prefix=${screenshot%.png}
    timeout 5 xdotool windowfocus --sync "$window"
    local commit_point detail_point next_point x y detail_y next_y
    commit_point=$(wait_text "Fixture commit 12") || fail "The latest commit row is not visible."
    read -r x y <<<"$commit_point"
    xdotool mousemove --window "$window" "$x" "$y" click 1
    detail_point=$(wait_text "New local branch") || fail "The clicked commit details did not expand."
    next_point=$(wait_text "Fixture commit 11") || fail "The next commit row is not visible."
    read -r _ detail_y <<<"$detail_point"
    read -r _ next_y <<<"$next_point"
    (( y < detail_y && detail_y < next_y )) || fail "Commit details did not appear between the selected and next commit rows."
    cp "$frame" "$prefix-inline-details.png"
    xdotool mousemove --window "$window" "$x" "$y" click 1
    click_text "Working Changes"
    click_text "history.txt"
    wait_text "Stage candidate alpha" >/dev/null || fail "Unified diff did not show the added line."
    cp "$frame" "$prefix-unified.png"
    click_text "Select hunk"
    wait_text "Stage selected 2" >/dev/null || fail "Selecting a hunk did not select both changed lines."
    click_text "Select hunk"
    click_text "Stage candidate alpha"
    click_text "Side by side"
    wait_text "Stage selected 1" >/dev/null || fail "Switching modes lost the selected line."
    wait_text "Before" >/dev/null || fail "Side-by-side diff was not displayed."
    cp "$frame" "$prefix-split.png"

    click_text "Stage selected 1"
    local until=$((SECONDS + 15))
    while ! git -C "$repo" show :history.txt | grep -Fx 'Stage candidate alpha' >/dev/null; do
        (( SECONDS < until )) || fail "The selected line never reached the Git index."
        sleep 0.2
    done
    local expected="$work/expected-history"
    git -C "$repo" show HEAD:history.txt >"$expected"
    printf 'Stage candidate alpha\n' >>"$expected"
    git -C "$repo" show :history.txt | cmp - "$expected" || fail "The Git index changed beyond the selected line."
    printf 'Leave candidate beta\n' >>"$expected"
    cmp "$repo/history.txt" "$expected" || fail "Staging changed the working file."
    python3 - "$workspace" <<'PYTHON' || fail "Side-by-side preference was not saved."
import json
import sys
with open(sys.argv[1], encoding="utf-8") as file:
    assert json.load(file)["split_diff"] is True
PYTHON

    click_text "Unstaged"
    wait_text "Leave candidate beta" >/dev/null || fail "Remaining unstaged line is missing."
    xdotool key Escape
    wait_text "Working Changes" >/dev/null || fail "Escape did not dismiss the diff."
    echo "GPUI switched diff modes, staged only the selected line, and dismissed the diff with Escape."

    click_text "Find commits"
    wait_text "Loaded commits" >/dev/null || fail "The toolbar search button did not open the search panel."
    click_text "Filters"
    click_text "Name or email"
    xdotool type --clearmodifiers 'no-such-author'
    wait_text "No matches in loaded commits" >/dev/null || fail "Author filter did not exclude unmatched commits."
    xdotool key ctrl+a BackSpace
    wait_text "Loaded commits" >/dev/null || fail "Clearing author filter did not reset search."
    xdotool key Escape
    xdotool key ctrl+f
    wait_text "Loaded commits" >/dev/null || fail "Ctrl+F did not open native commit search."
    xdotool type --clearmodifiers 'Fixture commit 4'
    # Tesseract on both runner architectures read the small numeral 1 as l.
    wait_text "1 match" "l match" "I match" >/dev/null || fail "The fixture commit was not found."
    xdotool key Return
    wait_text "New local branch" >/dev/null || fail "Enter did not open the matched commit details."
    cp "$frame" "$prefix-search.png"
    click_text "review-proof.txt"
    wait_text "Search verified marker" >/dev/null || fail "The opened commit did not show the expected file diff."
    cp "$frame" "$prefix-search-diff.png"
    echo "GPUI found the fixture commit using Ctrl+F, opened its details using Enter, and showed its file diff."

    xdotool key Escape
    wait_text "Find commits" >/dev/null || fail "Commit diff did not close before resizing."
    # The clean workspace starts at 190 px; the 6 px splitter follows it.
    xdotool mousemove --window "$window" 193 330 mousedown 1 \
        sleep 0.25 mousemove --window "$window" 313 330 sleep 0.5 mouseup 1
    local until=$((SECONDS + 8))
    while ! python3 - "$workspace" <<'PYTHON'
import json
import sys
with open(sys.argv[1], encoding="utf-8") as file:
    width = json.load(file).get("sidebar", {}).get("preferred_width", 190)
    sys.exit(0 if 300 <= width <= 320 else 1)
PYTHON
    do
        (( SECONDS < until )) || fail "Dragging the sidebar splitter did not persist the new width."
        sleep 0.2
    done
    import -window "$window" "$prefix-sidebar.png"
    xdotool key Home
    until=$((SECONDS + 8))
    while ! python3 - "$workspace" <<'PYTHON'
import json
import sys
with open(sys.argv[1], encoding="utf-8") as file:
    sys.exit(0 if json.load(file)["sidebar"]["preferred_width"] == 190 else 1)
PYTHON
    do
        (( SECONDS < until )) || fail "Home did not restore the default sidebar width."
        sleep 0.2
    done
    echo "GPUI dragged the sidebar wider, persisted the width, and reset it with Home."

    click_text "Find branch/tag"
    xdotool type --clearmodifiers 'missing-ref'
    wait_text "No matching refs" >/dev/null || fail "Ref search did not show its empty state."
    wait_text "Fixture commit 4" >/dev/null || fail "Typing a ref query changed the selected visible commit."
    xdotool key Escape
    click_text "Find branch/tag"
    xdotool type --clearmodifiers 'TOPIC'
    wait_text "Local branches" >/dev/null || fail "Case-insensitive ref search did not find the matching branch."
    xdotool key Return
    local branch_until=$((SECONDS + 15))
    while ! python3 - "$workspace" <<'PYTHON_BRANCH'
import json
import sys
with open(sys.argv[1], encoding="utf-8") as file:
    sys.exit(0 if json.load(file)["recent"][0]["branch"] == ["branch", "topic"] else 1)
PYTHON_BRANCH
    do
        (( SECONDS < branch_until )) || fail "Enter did not select the only matching branch."
        sleep 0.2
    done
    wait_text "Fixture commit 8" >/dev/null || fail "The graph did not switch to the topic branch."
    cp "$frame" "$prefix-ref-search.png"
    echo "GPUI filtered refs without altering history until Enter selected the matching branch."

    commit_staged_line
}

commit_staged_line() {
    local message='Commit only the staged line'
    local parent before expected draft until
    parent=$(git -C "$repo" rev-parse HEAD)
    before="$work/before-commit"
    expected="$work/expected-commit"
    cp "$repo/history.txt" "$before"
    git -C "$repo" show :history.txt >"$expected"
    draft=$(python3 - "$workspace" <<'PYTHON'
import json
import sys
with open(sys.argv[1], encoding="utf-8") as file:
    print(json.load(file)["recent"][0]["worktree"])
PYTHON
    )
    [[ $draft =~ ^v2-[a-fA-F0-9.-]+$ ]] || fail "No valid worktree identity available for the draft."
    draft="$XDG_STATE_HOME/git-graph/commit-drafts/$draft"
    click_text "Working Changes"
    click_text "Commit message"
    xdotool type --clearmodifiers "$message"
    until=$((SECONDS + 15))
    while ! printf '%s' "$message" | cmp - "$draft" 2>/dev/null; do
        (( SECONDS < until )) || fail "Typing a commit message did not persist the draft."
        sleep 0.2
    done
    click_text "Commit staged changes"
    until=$((SECONDS + 20))
    while [[ $(git -C "$repo" rev-parse HEAD) == "$parent" || -e $draft ]]; do
        (( SECONDS < until )) || fail "Commit did not finish and clear the draft."
        sleep 0.2
    done
    [[ $(git -C "$repo" rev-parse HEAD^) == "$parent" ]] || fail "Commit did not advance HEAD by one."
    [[ $(git -C "$repo" log -1 --format=%s) == "$message" ]] || fail "Commit used a different message."
    git -C "$repo" show HEAD:history.txt | cmp - "$expected" || fail "Commit included more than the staged line."
    cmp "$repo/history.txt" "$before" || fail "Commit changed the working file."
    git -C "$repo" diff --cached --quiet || fail "The index still contains staged changes."
    import -window "$window" "${screenshot%.png}-commit.png"
    echo "GPUI saved a draft and committed only the staged line while preserving the unstaged edit."
}

review_branch_workflows() {
    timeout 5 xdotool windowfocus --sync "$window"
    local until
    check_ref() {
        local path=$1 ref=$2 expected=$3 until=$((SECONDS + 20))
        while true; do
            if git -C "$path" show-ref --verify --quiet "$ref"; then
                [[ $expected == present ]] && break
            else
                [[ $expected == absent ]] && break
            fi
            (( SECONDS < until )) || fail "Expected $ref to be $expected."
            sleep 0.2
        done
    }
    click_text "Fixture commit 12"
    click_text "New local branch"
    click_text "New branch name"
    xdotool type --clearmodifiers 'ui-local'
    click_text "Create branch"
    check_ref "$repo" refs/heads/ui-local present
    wait_text "Ready" >/dev/null || fail "Local branch refresh not complete."
    click_text "Fixture commit 12"
    click_text "New origin branch"
    click_text "New branch name"
    xdotool type --clearmodifiers 'ui-remote'
    click_text "Create branch"
    check_ref "$origin" refs/heads/ui-remote present
    wait_text "Ready" >/dev/null || fail "Origin branch refresh not complete."
    click_text "Include origin"
    until=$((SECONDS + 15))
    while ! python3 - "$workspace" <<'PYTHON'
import json, sys
assert json.load(open(sys.argv[1]))["recent"][0]["origin"] is True
PYTHON
    do
        (( SECONDS < until )) || fail "Origin switch did not persist."
        sleep 0.2
    done
    click_text "Find branch/tag"
    xdotool type --clearmodifiers 'origin/ui-remote'
    xdotool key Return
    click_text "Manage selected branch"
    click_text "New branch name"
    xdotool type --clearmodifiers 'ui-renamed'
    click_text "Rename branch"
    click_text "Confirm branch change"
    check_ref "$origin" refs/heads/ui-renamed present
    check_ref "$origin" refs/heads/ui-remote absent
    wait_text "Ready" >/dev/null || fail "Rename refresh not complete."
    click_text "Find branch/tag"
    xdotool type --clearmodifiers 'origin/ui-renamed'
    xdotool key Return
    click_text "Manage selected branch"
    click_text "Delete"
    click_text "Confirm branch change"
    check_ref "$origin" refs/heads/ui-renamed absent
    wait_text "Ready" >/dev/null || fail "Delete refresh not complete."
    click_text "All branches"
    wait_text "Ready" >/dev/null || fail "All branches refresh not complete."
    click_text "Fetch origin"
    check_ref "$repo" refs/remotes/origin/fetch-fixture present
    check_ref "$repo" refs/remotes/origin/gone absent
    click_text "Preview local cleanup"
    click_text "origin/gone"
    click_text "Review selected branches"
    click_text "Confirm branch deletion"
    check_ref "$repo" refs/heads/gone absent
    git -C "$repo" rev-parse HEAD | cmp - "$work/head-before" || fail "Branch workflow moved the checkout."
    git -C "$repo" diff --quiet || fail "Branch workflow changed working files."
    git -C "$repo" diff --cached --quiet || fail "Branch workflow changed the index."
    wait_text "Ready" >/dev/null || fail "Cleanup refresh not complete."
    import -window "$window" "${screenshot%.png}-operations.png"
    echo "Native UI created local/origin branches, reviewed rename/delete, fetched and cleaned a stale local branch without changing the checkout."

    click_text "Compare branches"
    click_text "Find branch/tag"
    xdotool type --clearmodifiers 'topic'
    xdotool key Return
    wait_text "Select another branch" >/dev/null || fail "Comparison base was not selected."
    # The ref input keeps focus after selecting a comparison base.
    xdotool key ctrl+a
    xdotool type --clearmodifiers 'ui-local'
    xdotool key Return
    wait_text "Merge base" >/dev/null || fail "Comparison result did not open."
    click_text "history.txt"
    wait_text "Fixture change 12" >/dev/null || fail "Comparison diff did not show the target change."
    cp "$frame" "${screenshot%.png}-comparison.png"
    xdotool key Escape
    wait_text "Merge base" >/dev/null || fail "Comparison diff did not close."
    echo "Native UI compared two local branches and rendered their changed-file diff."
}

review_conflict() {
    timeout 5 xdotool windowfocus --sync "$window"
    click_text "Working Changes"
    wait_text "1 unresolved conflict" "l unresolved conflict" "I unresolved conflict" >/dev/null ||
        fail "Working Changes did not report the unresolved conflict."
    click_text "conflict-note.txt"
    click_text "Open text editor"
    local until=$((SECONDS + 20)) candidate editor='' colors
    local editor_frame="${screenshot%.png}-editor.png"
    while (( SECONDS < until )); do
        for candidate in $(xdotool search --onlyvisible --name 'conflict-note[.]txt' || true); do
            if xprop -id "$candidate" WM_CLASS | grep -Ei 'gnome-text-editor|gedit|kate|mousepad' >/dev/null &&
                import -window "$candidate" "$editor_frame" 2>/dev/null; then
                colors=$(identify -format '%k' "$editor_frame")
                if [[ $colors =~ ^[0-9]+$ ]] && (( colors >= 16 )); then
                    editor=$candidate
                    break
                fi
            fi
        done
        [[ -z $editor ]] || break
        sleep 0.2
    done
    [[ -n $editor ]] || fail "No native text editor opened the selected file."
    cmp "$repo/conflict-note.txt" "$work/conflict-before" || fail "Opening the editor modified the file."
    cmp "$repo/.git/index" "$work/index-before" || fail "Opening the editor modified the index."
    git -C "$repo" rev-parse HEAD | cmp - "$work/head-before" || fail "Opening the editor moved HEAD."
    echo "GPUI opened the conflict in a native text editor without modifying the file, index, or HEAD."
}


resume_history() {
    timeout 5 xdotool windowfocus --sync "$window"
    xdotool key ctrl+f
    wait_text "Loaded commits" >/dev/null || fail "Commit search did not open."
    xdotool type --clearmodifiers 'Viewport resume marker'
    wait_text "1 match" "l match" "I match" >/dev/null || fail "The old fixture commit was not found."
    xdotool key Return
    wait_text "New local branch" >/dev/null || fail "The old commit did not expand."
    xdotool key Escape
    local point x y original_y restored_y deadline selected
    point=$(wait_text "Viewport resume marker") || fail "The old commit was not visible."
    read -r x y <<<"$point"
    xdotool mousemove --window "$window" "$x" "$y" click --repeat 25 --delay 30 5
    point=$(wait_text "Viewport resume marker") || fail "The old commit was not visible after scrolling."
    read -r _ original_y <<<"$point"
    wait_text "resume-proof.txt" >/dev/null || fail "The original commit details were not visible."
    cp "$frame" "${screenshot%.png}-resume-before.png"

    # Use the regular Recent action; do not seed any history state.
    click_text "Recent"
    click_text "gpui-smoke-repo"
    wait_text "resume-proof.txt" >/dev/null || fail "Recent did not restore the selected commit."
    selected=$(git -C "$repo" log -1 --format=%H --grep='^Viewport resume marker$')
    python3 - "$workspace" "$selected" "$(git -C "$repo" rev-parse HEAD)" <<'PYTHON_RESUME' || fail "No selected SHA and scrolled viewport were persisted."
import json
import sys
with open(sys.argv[1], encoding="utf-8") as file:
    history = json.load(file)["recent"][0]["history"]
assert history["selected"] == sys.argv[2], history
assert history["top_commit"] and history["top_commit"] != sys.argv[3], history
PYTHON_RESUME
    kill "$pid"
    wait "$pid" 2>/dev/null || true
    "$app" "$repo" >"$work/app.log" 2>&1 &
    pid=$!
    window=''
    deadline=$((SECONDS + 30))
    while (( SECONDS < deadline )); do
        kill -0 "$pid" 2>/dev/null || fail "GPUI exited before restoring history."
        windows=$(xdotool search --all --onlyvisible --pid "$pid" --name '^Git Graph \| gpui-smoke-repo$') || windows=''
        if [[ -n $windows ]]; then
            window=${windows%%$'\n'*}
            break
        fi
        sleep 0.25
    done
    [[ -n $window ]] || fail "The restarted app did not open the fixture."
    wait_text "resume-proof.txt" >/dev/null || fail "Restart did not restore selected commit details."
    point=$(wait_text "Viewport resume marker") || fail "Restart did not restore the scrolled viewport."
    read -r _ restored_y <<<"$point"
    (( restored_y >= original_y - 32 && restored_y <= original_y + 32 )) ||
        fail "The selected row moved more than one row after restart."
    cp "$frame" "${screenshot%.png}-resume-after.png"
    echo "GPUI restored the selected commit and scrolled viewport from Recent and after restart."
}

deadline=$((SECONDS + 30))
while (( SECONDS < deadline )); do
    kill -0 "$pid" 2>/dev/null || fail "GPUI exited before rendering its repository."
    windows=$(xdotool search --all --onlyvisible --pid "$pid" --name '^Git Graph \| gpui-smoke-repo$') || windows=''
    if [[ -n $windows ]]; then
        window=${windows%%$'\n'*}
        # Title assignment is synchronous with layout, not presentation. Poll
        # actual capture until the GPU has presented a non-blank window.
        if import -window "$window" "$screenshot" 2>/dev/null; then
            kill -0 "$pid" 2>/dev/null || fail "GPUI exited before rendering its repository."
            colors=$(identify -format '%k' "$screenshot")
            if [[ $colors =~ ^[0-9]+$ ]] && (( colors >= 16 )) &&
                convert "$screenshot" -depth 8 -format '%c' histogram:info:- | grep -i "#$color" >/dev/null; then
                python3 - "$XDG_STATE_HOME/git-graph/workspace.json" "$repo" "$theme" <<'PYTHON' || fail "GPUI did not remember the opened repository."
import json
import os
import sys
with open(sys.argv[1]) as file:
    state = json.load(file)
assert state["recent"][0]["path"] == os.path.realpath(sys.argv[2])
assert state["theme"] == sys.argv[3]
PYTHON
                echo "GPUI rendered the disposable Git history in a native X11 window ($theme theme, $colors colors)."
                if command -v xwininfo >/dev/null; then
                    xwininfo -id "$window" | grep -E 'Depth:|Visual:' || true
                fi
                if [[ $journey == review ]]; then
                    review_working_changes
                elif [[ $journey == resume ]]; then
                    resume_history
                elif [[ $journey == workflows ]]; then
                    review_branch_workflows
                elif [[ $journey == conflict ]]; then
                    review_conflict
                elif [[ $journey == vietnamese ]]; then
                    wait_text "Thay đổi chưa commit" >/dev/null || fail "Vietnamese Working Changes label was not displayed."
                    wait_text "Tìm commit" >/dev/null || fail "Vietnamese search label was not displayed."
                    python3 - "$workspace" <<'PYTHON' || fail "Opening the repository did not preserve Vietnamese."
import json
import sys
with open(sys.argv[1], encoding="utf-8") as file:
    assert json.load(file)["locale"] == "vi"
PYTHON
                    echo "GPUI restored Vietnamese on startup and displayed translated controls."
                fi
                exit 0
            fi
        fi
    fi
    sleep 0.2
done
fail "No painted GPUI repository window was captured."
