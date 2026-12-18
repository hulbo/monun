#!/usr/bin/env bash
# macOS: puts the release build into dist/Monun.app, and with --dmg a disk image of it beside it
# (dist/Monun-<version>-mac.dmg: the app and a link to Applications to drag it onto).
#
#   cargo build --release -p monun && bash scripts/mac-bundle.sh [--dmg]
#
# The app is signed ad hoc (no Apple developer ID): Apple Silicon runs nothing unsigned, and a
# bundle changed after linking needs its signature made again. Downloaded, macOS asks once before
# opening it (System Settings › Privacy & Security › Open Anyway); built on the Mac, it opens.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

# The workspace's version: the first `version = ` at the start of a line ([workspace.package]).
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
if [ -z "$version" ]; then
    echo "mac-bundle: no version in Cargo.toml" >&2
    exit 1
fi
exe="target/release/monun"
if [ ! -x "$exe" ]; then
    echo "mac-bundle: build it first: cargo build --release -p monun" >&2
    exit 1
fi

app="dist/Monun.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
sed "s/@VERSION@/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
cp "$exe" "$app/Contents/MacOS/monun"
cp assets/app-icon/monun.icns "$app/Contents/Resources/monun.icns"
# The licences, as the Windows setup installs them beside the exe.
cp LICENSE-MIT LICENSE-APACHE NOTICE ATTRIBUTION.md "$app/Contents/Resources/"
if [ -f dist/THIRD-PARTY-LICENSES.txt ]; then
    cp dist/THIRD-PARTY-LICENSES.txt "$app/Contents/Resources/"
fi
codesign --force --deep --sign - "$app"
echo "mac-bundle: $app ($version)"

if [ "${1:-}" = "--dmg" ]; then
    stage="$(mktemp -d)"
    trap 'rm -rf "$stage"' EXIT
    cp -R "$app" "$stage/"
    ln -s /Applications "$stage/Applications"
    dmg="dist/Monun-$version-mac.dmg"
    rm -f "$dmg"
    hdiutil create -volname "Monun $version" -srcfolder "$stage" -format UDZO -ov "$dmg"
    echo "mac-bundle: $dmg"
fi
