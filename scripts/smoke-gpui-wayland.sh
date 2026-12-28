#!/usr/bin/env bash
# Run inside Xvfb; Weston uses X11 as its output, while GPUI gets only Wayland.
set -euo pipefail

app=$(realpath "${1:?pass the GPUI executable}")
screenshot=$(realpath -m "${2:?pass a path for the screenshot}")
: "${DISPLAY:?run this smoke inside Xvfb}"
work=$(mktemp -d)
compositor=''
pid=''
cleanup() {
    local status=$?
    if (( status != 0 )); then
        tail -n 60 "$work"/{weston,app,shot}.log >&2 || true
    fi
    for process in "$pid" "$compositor"; do
        if [[ -n $process ]]; then
            kill "$process" 2>/dev/null || true
            wait "$process" 2>/dev/null || true
        fi
    done
    rm -rf "$work"
}
trap cleanup EXIT

export XDG_RUNTIME_DIR="$work/runtime" XDG_STATE_HOME="$work/state"
export XDG_CONFIG_HOME="$work/config" XDG_CACHE_HOME="$work/cache" XDG_DATA_HOME="$work/data"
export WAYLAND_DISPLAY=git-graph-ci LIBGL_ALWAYS_SOFTWARE=1
unset WAYLAND_SOCKET
mkdir -m 0700 "$XDG_RUNTIME_DIR"

repo="$work/gpui-wayland-fixture"
git init -q -b main "$repo"
printf 'Disposable Wayland fixture\n' >"$repo/fixture.txt"
git -C "$repo" add fixture.txt
git -C "$repo" -c user.name=Smoke -c user.email=smoke@example.invalid commit -qm 'Wayland fixture ready'

# Unlike Weston's headless backend, the nested backend exposes a wl_seat,
# which GPUI requires. It renders to the disposable Xvfb display.
weston --no-config --backend=x11-backend.so --use-pixman \
    --width=1366 --height=900 --socket="$WAYLAND_DISPLAY" >"$work/weston.log" 2>&1 &
compositor=$!
deadline=$((SECONDS + 15))
until [[ -S $XDG_RUNTIME_DIR/$WAYLAND_DISPLAY ]]; do
    (( SECONDS < deadline )) && kill -0 "$compositor" 2>/dev/null ||
        { echo 'Private Weston compositor did not start.' >&2; exit 1; }
    sleep 0.2
done

env -u DISPLAY "$app" "$repo" >"$work/app.log" 2>&1 &
pid=$!
deadline=$((SECONDS + 45))
while (( SECONDS < deadline )) && kill -0 "$pid" "$compositor" 2>/dev/null; do
    if timeout 5 import -window root "$work/frame.png" >"$work/shot.log" 2>&1 &&
        convert "$work/frame.png" -colorspace gray -auto-level -resize 200% "$work/ocr.png" &&
        tesseract "$work/ocr.png" stdout -l eng --psm 11 2>/dev/null |
            grep -iF 'Wayland fixture ready' >/dev/null; then
        cp "$work/frame.png" "$screenshot"
        echo 'Installed GPUI rendered the fixture commit on native Wayland (nested Weston; no X display available to GPUI).'
        exit 0
    fi
    sleep 0.3
done
echo 'No Wayland compositor screenshot displayed the fixture commit.' >&2
exit 1
