#!/usr/bin/env bash
# Capture a Linux desktop walkthrough with an isolated Git fixture and app profile.
# Dependencies: Git >=2.43, Node >=20, Xvfb/xauth, xdotool, WebKitWebDriver,
# tauri-driver, xprop, Mousepad (or another supported text editor),
# ffmpeg (x11grab/libx264/drawtext), DejaVu Sans.
# Run: scripts/demo-linux.sh /path/to/git-graph-desktop /path/to/private-demo.mp4
set -euo pipefail
app=$(realpath -e -- "${1:?pass the packaged Git Graph executable}")
output=$(realpath -m -- "${2:?pass the destination MP4 path}")
[[ -x "$app" && "$output" == *.mp4 && ! -e "$output" ]]
for tool in git node xvfb-run xauth xdotool xprop WebKitWebDriver tauri-driver ffmpeg; do
  command -v "$tool" >/dev/null || { echo "Missing dependency: $tool" >&2; exit 1; }
done
script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
export WEBKIT_DISABLE_DMABUF_RENDERER=1
# Own the display and isolate persisted settings/config from the operator's session.
exec xvfb-run -a -s '-screen 0 1366x900x24 -nolisten tcp' dbus-run-session -- bash -eu -o pipefail -c '
  work=$(mktemp -d)
  export XDG_CONFIG_HOME="$work/config" XDG_DATA_HOME="$work/data" XDG_CACHE_HOME="$work/cache"
  # Never inherit an external worktree, repository, index or Git config.
  for var in "${!GIT_@}"; do unset "$var"; done
  export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null
  export DEMO_CAPTION="$work/caption"
  mkdir -p "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_CACHE_HOME"
  : > "$DEMO_CAPTION"
  cleanup() {
    if [[ -n ${capture:-} ]]; then kill -INT "$capture" 2>/dev/null || true; wait "$capture" 2>/dev/null || true; fi
    rm -rf -- "$work"
  }
  trap cleanup EXIT
  ffmpeg -hide_banner -loglevel warning -nostdin -f x11grab -framerate 25 -video_size 1366x900 \
    -i "$DISPLAY" -vf "drawtext=font=DejaVu Sans:textfile=$DEMO_CAPTION:reload=1:x=24:y=h-th-18:fontcolor=white:fontsize=24:box=1:boxcolor=black@0.9:boxborderw=7" \
    -c:v libx264 -threads 2 -preset veryfast -crf 23 -pix_fmt yuv420p -movflags +faststart \
    "$work/demo.mp4" 2>"$work/ffmpeg.log" &
  capture=$!
  node "$1/demo-linux.mjs" "$2" "$work"
  kill -INT "$capture"
  # FFmpeg returns 255 for an intentional SIGINT, after finalizing MP4.
  wait "$capture" || [[ $? -eq 255 ]]
  capture=
  [[ -s "$work/demo.mp4" ]] || { cat "$work/ffmpeg.log" >&2; exit 1; }
  mv -n -- "$work/demo.mp4" "$3"
  [[ ! -e "$work/demo.mp4" ]] || { echo "Output already exists: $3" >&2; exit 1; }
  printf "Saved walkthrough: %s\n" "$3"
' demo "$script_dir" "$app" "$output"
