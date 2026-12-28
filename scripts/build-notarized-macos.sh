#!/usr/bin/env bash
# Called only on an authorized macOS CI signing ref. Never fall back to ad-hoc signing.
set -euo pipefail
binary=${1:?pass the built native executable}
out=${2:?pass output directory}
for key in APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_SIGNING_IDENTITY APPLE_API_KEY APPLE_API_ISSUER APPLE_API_KEY_P8; do
    if [[ -z "${!key:-}" ]]; then
        printf 'Missing notarization secret: %s\n' "$key" >&2; exit 1
    fi
done
[[ "$APPLE_SIGNING_IDENTITY" == 'Developer ID Application: '* ]] || { echo 'Expected a Developer ID Application identity.' >&2; exit 1; }
umask 077
work=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/git-graph-notary.XXXXXX")
export GPUI_SIGNING_KEYCHAIN="$work/signing.keychain-db" GPUI_NOTARY_KEY_PATH="$work/notary.p8"
cleanup() {
    security delete-keychain "$GPUI_SIGNING_KEYCHAIN" >/dev/null 2>&1 || true
    rm -rf -- "$work"
}
trap cleanup EXIT
keychain_password=$(openssl rand -hex 24)
printf '%s' "$APPLE_CERTIFICATE" | base64 -D > "$work/certificate.p12"
printf '%s\n' "$APPLE_API_KEY_P8" > "$GPUI_NOTARY_KEY_PATH"
unset APPLE_CERTIFICATE APPLE_API_KEY_P8
security create-keychain -p "$keychain_password" "$GPUI_SIGNING_KEYCHAIN"
security set-keychain-settings -lut 7200 "$GPUI_SIGNING_KEYCHAIN"
security unlock-keychain -p "$keychain_password" "$GPUI_SIGNING_KEYCHAIN"
security import "$work/certificate.p12" -k "$GPUI_SIGNING_KEYCHAIN" -P "$APPLE_CERTIFICATE_PASSWORD" -T /usr/bin/codesign
security set-key-partition-list -S apple-tool:,apple: -s -k "$keychain_password" "$GPUI_SIGNING_KEYCHAIN" >/dev/null
security find-identity -v -p codesigning "$GPUI_SIGNING_KEYCHAIN" | grep -F "$APPLE_SIGNING_IDENTITY" >/dev/null
unset APPLE_CERTIFICATE_PASSWORD keychain_password
bash "$(dirname "$0")/package-gpui.sh" "$binary" "$out" release
