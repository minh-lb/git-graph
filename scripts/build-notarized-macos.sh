#!/usr/bin/env bash
# Run on a clean macOS CI runner with Github Actions release secrets.
set -euo pipefail
for key in APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_SIGNING_IDENTITY APPLE_API_KEY APPLE_API_ISSUER APPLE_API_KEY_P8; do
  if [[ -z "${!key:-}" ]]; then
    printf 'Missing notarization secret: %s\n' "$key" >&2
    exit 1
  fi
done
if [[ "$APPLE_SIGNING_IDENTITY" != "Developer ID Application: "* ]]; then
  echo "Expected the Developer ID Application signing identity." >&2
  exit 1
fi
umask 077
work=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/git-graph-notary.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
export APPLE_API_KEY_PATH="$work/notary.p8"
printf '%s\n' "$APPLE_API_KEY_P8" > "$APPLE_API_KEY_PATH"
unset APPLE_API_KEY_P8

npm run desktop -- build --ci --bundles dmg -- --locked
shopt -s nullglob
images=(src-tauri/target/release/bundle/dmg/*.dmg)
[[ "${#images[@]}" == 1 ]] || { echo "Expected one DMG." >&2; exit 1; }
image=${images[0]}
codesign --verify --strict "$image"
codesign -dv --verbose=4 "$image" 2>&1 | grep -q '^Authority=Developer ID Application:'
# Tauri signs the DMG and notarizes the app. Submit and staple the actual
# distributed DMG as well; no release can proceed on rejection/timeout.
xcrun notarytool submit "$image" --key "$APPLE_API_KEY_PATH" \
  --key-id "$APPLE_API_KEY" --issuer "$APPLE_API_ISSUER" \
  --wait --timeout 15m --output-format json > "$work/result.json"
python3 - "$work/result.json" <<'PY'
import json, sys
with open(sys.argv[1]) as file:
    result = json.load(file)
if result.get("status") != "Accepted":
    sys.exit(f"Apple notarization did not accept the DMG (submission: {result.get('id')})")
PY
xcrun stapler staple "$image"
xcrun stapler validate "$image"
