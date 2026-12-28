#!/usr/bin/env bash
# Build GPUI installers; this script does not publish.
set -euo pipefail
repo=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
binary=$(python3 -c 'import os,sys;print(os.path.realpath(sys.argv[1]))' "${1:?pass a native GPUI executable}")
test -f "$binary" && test -x "$binary"
mkdir -p "${2:?pass an output directory}"
out=$(cd -- "$2" && pwd)
# Ask Cargo to parse the manifest; Ubuntu 22.04's Python has no tomllib.
version=$(cargo metadata --locked --no-deps --format-version 1 \
    --manifest-path "$repo/desktop-gpui/Cargo.toml" | python3 -c '
import json
import re
import sys
(version,) = (pkg["version"] for pkg in json.load(sys.stdin)["packages"]
              if pkg["name"] == "git-graph-gpui")
if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
    sys.exit("Expected a stable base version")
print(version)
')
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
stage="$work/stage"
id=io.github.minh-lb.git-graph.gpui
name="Git Graph GPUI Preview"
package=git-graph-gpui-preview
package_version="$version~gpui"
description="Native Git history viewer (GPUI preview)"
notice_options=()
case "${3:-preview}" in
    preview) ;;
    release)
        id=io.github.minh-lb.git-graph
        name="Git Graph"
        package=git-graph
        package_version="$version"
        description="Native Git history viewer"
        notice_options=(--strict)
        ;;
    *) echo "Expected package mode preview or release." >&2; exit 2 ;;
esac
case "$(uname -s)" in
    Linux)
        arch=$(dpkg --print-architecture)
        case "$arch" in
            amd64) machine="Advanced Micro Devices X86-64" ;;
            arm64) machine="AArch64" ;;
            *) echo "Unsupported Debian architecture: $arch" >&2; exit 1 ;;
        esac
        actual_machine=$(LC_ALL=C readelf -h "$binary" | sed -n 's/^ *Machine: *//p')
        [[ $actual_machine == "$machine" ]]
        install -Dm755 "$binary" "$stage/usr/bin/git-graph-gpui"
        for notice in LICENSE-APACHE README.git-graph.md; do
            install -Dm644 "$repo/desktop-gpui/vendor/gpui_platform_linux/$notice" \
                "$stage/usr/share/doc/$package/gpui-platform-linux-$notice"
        done
        python3 "$repo/scripts/gpui-notices.py" "$repo/desktop-gpui/Cargo.toml" \
            "$stage/usr/share/doc/$package/third-party" ${notice_options[@]+"${notice_options[@]}"}
        install -Dm644 "$repo/desktop-gpui/icons/256x256.png" "$stage/usr/share/icons/hicolor/256x256/apps/$id.png"
        mkdir -p "$stage/DEBIAN" "$stage/usr/share/applications" "$work/debian"
        cat >"$stage/usr/share/applications/$id.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=$name
Exec=git-graph-gpui
Icon=$id
Terminal=false
Categories=Development;RevisionControl;
DESKTOP
        cat >"$work/debian/control" <<CONTROL
Source: $package
Section: devel
Priority: optional
Maintainer: Git Graph contributors <minh-lb@users.noreply.github.com>

Package: $package
Architecture: any
Description: $description
CONTROL
        deps=$(cd "$work" && dpkg-shlibdeps -O -e "$stage/usr/bin/git-graph-gpui")
        [[ $deps == shlibs:Depends=* && $deps != shlibs:Depends= ]]
        cat >"$stage/DEBIAN/control" <<CONTROL
Package: $package
Version: $package_version
Section: devel
Priority: optional
Architecture: $arch
Maintainer: Git Graph contributors <minh-lb@users.noreply.github.com>
Depends: ${deps#shlibs:Depends=}, git, libvulkan1, mesa-vulkan-drivers | vulkan-icd, xdg-desktop-portal
Recommends: xdg-desktop-portal-gtk | xdg-desktop-portal-backend
Description: $description
CONTROL
        dpkg-deb --root-owner-group --build "$stage" "$out/$package-$version-ubuntu-$arch.deb"
        ;;
    Darwin)
        arch=$(uname -m)
        case "$arch" in
            arm64|x86_64) ;;
            *) echo "Unsupported macOS architecture: $arch" >&2; exit 1 ;;
        esac
        app="$stage/$name.app"
        install -d "$app/Contents/MacOS" "$app/Contents/Resources"
        install -m755 "$binary" "$app/Contents/MacOS/git-graph-gpui"
        install -m644 "$repo/desktop-gpui/icons/icon.icns" "$app/Contents/Resources/icon.icns"
        lipo "$app/Contents/MacOS/git-graph-gpui" -verify_arch "$arch"
        python3 - "$app/Contents/Info.plist" "$id" "$name" "$version" <<'PYTHON'
import plistlib
import sys
file, bundle, name, version = sys.argv[1:]
with open(file, "wb") as output:
    plistlib.dump({
        "CFBundleDisplayName": name,
        "CFBundleExecutable": "git-graph-gpui",
        "CFBundleIconFile": "icon.icns",
        "CFBundleIdentifier": bundle,
        "CFBundleName": name,
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": version,
        "CFBundleVersion": version,
        "LSMinimumSystemVersion": "15.0",
        "NSHighResolutionCapable": True,
    }, output)
PYTHON
        python3 "$repo/scripts/gpui-notices.py" "$repo/desktop-gpui/Cargo.toml" \
            "$app/Contents/Resources/third-party" ${notice_options[@]+"${notice_options[@]}"}
        plutil -lint "$app/Contents/Info.plist"
        if [[ -n ${GPUI_SIGNING_KEYCHAIN:-} || -n ${GPUI_NOTARY_KEY_PATH:-} ]]; then
            [[ ${3:-preview} == release ]]
            : "${GPUI_SIGNING_KEYCHAIN:?}" "${GPUI_NOTARY_KEY_PATH:?}" "${APPLE_SIGNING_IDENTITY:?}" "${APPLE_API_KEY:?}" "${APPLE_API_ISSUER:?}"
            notarize() {
                xcrun notarytool submit "$1" --key "$GPUI_NOTARY_KEY_PATH" --key-id "$APPLE_API_KEY" --issuer "$APPLE_API_ISSUER" --wait --timeout 15m --output-format json > "$work/notary.json"
                python3 - "$work/notary.json" <<'PYTHON'
import json, sys
with open(sys.argv[1]) as f:
    result = json.load(f)
if result.get("status") != "Accepted":
    sys.exit(f"Notarization rejected or incomplete (submission {result.get('id')})")
PYTHON
            }
            codesign --force --options runtime --timestamp --keychain "$GPUI_SIGNING_KEYCHAIN" --sign "$APPLE_SIGNING_IDENTITY" "$app"
            codesign --verify --deep --strict "$app"
            ditto -c -k --keepParent "$app" "$work/app.zip"
            notarize "$work/app.zip"
            xcrun stapler staple "$app"
            xcrun stapler validate "$app"
        else
            codesign --force --sign - "$app"
        fi
        codesign --verify --deep --strict "$app"
        ln -s /Applications "$stage/Applications"
        image="$out/$package-$version-macos-$arch.dmg"
        hdiutil create -quiet -srcfolder "$stage" -volname "$name" -format UDZO "$image"
        if [[ -n ${GPUI_SIGNING_KEYCHAIN:-} ]]; then
            codesign --force --timestamp --keychain "$GPUI_SIGNING_KEYCHAIN" --sign "$APPLE_SIGNING_IDENTITY" "$image"
            codesign --verify --strict "$image"
            notarize "$image"
            xcrun stapler staple "$image"
            xcrun stapler validate "$image"
        fi
        ;;
    *)
        echo "Only Ubuntu and macOS package candidates are supported." >&2
        exit 1
        ;;
esac
