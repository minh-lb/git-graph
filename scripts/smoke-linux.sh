#!/usr/bin/env bash
set -euo pipefail

app=${1:?pass the installed desktop executable}
work=$(mktemp -d)
export XDG_CONFIG_HOME="$work/config" XDG_DATA_HOME="$work/data" XDG_CACHE_HOME="$work/cache"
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
# GTK may replace a window between search and focus.
deadline=$((SECONDS + 25))
focused=false
while (( SECONDS < deadline )); do
  kill -0 "$pid" 2>/dev/null || fail "Git Graph exited before startup."
  windows=$(xdotool search --onlyvisible --name '^Git Graph$' 2>/dev/null) || windows=
  while IFS= read -r window; do
    if [[ -n "$window" ]] && xdotool windowfocus "$window" 2>/dev/null; then
      focused=true
      break 2
    fi
  done <<< "$windows"
  sleep 0.25
done
[[ "$focused" == true ]] || fail "Could not focus the Git Graph window."
# A visible native picker proves the packaged webview can invoke the dialog.
sleep 2
xdotool key --clearmodifiers ctrl+o
deadline=$((SECONDS + 15))
while (( SECONDS < deadline )); do
  kill -0 "$pid" 2>/dev/null || fail "Git Graph exited before opening the picker."
  if xdotool search --onlyvisible --name '^Open a Git repository$' >/dev/null 2>&1; then
    echo "Desktop window and native folder picker opened successfully."
    exit 0
  fi
  sleep 0.25
done
fail "The native folder picker did not appear."
