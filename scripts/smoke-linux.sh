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
if ! timeout 25s xdotool search --sync --onlyvisible --name '^Git Graph$' >/dev/null; then
  cat "$work/app.log" >&2
  exit 1
fi
kill -0 "$pid"
echo "Desktop window mapped successfully."
