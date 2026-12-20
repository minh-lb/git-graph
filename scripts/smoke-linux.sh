#!/usr/bin/env bash
set -euo pipefail

app=${1:?pass the installed desktop executable}
work=$(mktemp -d)
export XDG_CONFIG_HOME="$work/config" XDG_DATA_HOME="$work/data" XDG_CACHE_HOME="$work/cache"
# WebKit helpers can outlive the app and write Mesa's cache during cleanup.
export MESA_SHADER_CACHE_DISABLE=true
cleanup() {
  if [[ -n ${pid:-} ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi
  rm -rf "$work"
}
trap cleanup EXIT
"$app" >"$work/app.log" 2>&1 &
pid=$!
fail() {
  printf '%s\n' "$1" >&2
  cat "$work/app.log" >&2
  exit 1
}
# A visible picker (not just a process) proves the packaged webview can
# invoke the native dialog. Xvfb/GTK can move focus between an initial window
# and the ready webview, so retry focus + shortcut until the picker appears.
deadline=$((SECONDS + 25))
next_open=0
while (( SECONDS < deadline )); do
  kill -0 "$pid" 2>/dev/null || fail "Git Graph exited before opening its picker."
  if xdotool search --onlyvisible --name '^Open a Git repository$' >/dev/null 2>&1; then
    echo "Desktop window and native folder picker opened successfully."
    exit 0
  fi
  if (( SECONDS >= next_open )); then
    windows=$(xdotool search --onlyvisible --name '^Git Graph$' 2>/dev/null) || windows=
    while IFS= read -r window; do
      if [[ -n "$window" ]] && xdotool windowfocus "$window" 2>/dev/null; then
        xdotool key --clearmodifiers --delay 100 ctrl+o 2>/dev/null || true
        next_open=$((SECONDS + 3))
        break
      fi
    done <<< "$windows"
  fi
  sleep 0.25
done
fail "The native folder picker did not appear."
