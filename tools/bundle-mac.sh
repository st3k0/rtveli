#!/usr/bin/env sh
# Put the Mac app together: Rtveli.app around a built `rtveli`, signed, and a Rtveli.dmg holding it.
#
#   tools/bundle-mac.sh [path/to/rtveli] [out-dir]
#
# Without a binary it builds one for this Mac (`cargo build --release -p rtveli-app`). The release
# workflow passes a universal one. The version comes from Cargo.toml.
#
# MACOS_SIGN_IDENTITY names a "Developer ID Application" certificate in the keychain to sign
# with, for hardened runtime and notarizing. Without it the app is signed ad hoc, which Apple
# silicon needs to run it at all; Gatekeeper then asks once, on the first open.
# THIRD_PARTY_LICENSES, if set, is a file copied into the app as its third-party notices.
set -eu
cd "$(dirname "$0")/.."

binary="${1:-}"
out="${2:-target/macos}"
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
[ -n "$version" ] || { echo "bundle-mac.sh: no version in Cargo.toml's [workspace.package]" >&2; exit 1; }

if [ -z "$binary" ]; then
  cargo build --release --locked -p rtveli-app
  binary=target/release/rtveli
fi
[ -x "$binary" ] || { echo "bundle-mac.sh: $binary isn't a program" >&2; exit 1; }

app="$out/Rtveli.app"
rm -rf "$app" "$out/Rtveli.dmg"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$binary" "$app/Contents/MacOS/rtveli"
cp deploy/macos/Rtveli.icns "$app/Contents/Resources/Rtveli.icns"
sed "s/@VERSION@/$version/g" deploy/macos/Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist" >/dev/null
cp LICENSE "$app/Contents/Resources/LICENSE"
if [ -n "${THIRD_PARTY_LICENSES:-}" ]; then
  cp "$THIRD_PARTY_LICENSES" "$app/Contents/Resources/THIRD_PARTY_LICENSES.txt"
fi

if [ -n "${MACOS_SIGN_IDENTITY:-}" ]; then
  codesign --force --options runtime --timestamp --sign "$MACOS_SIGN_IDENTITY" "$app"
else
  codesign --force --sign - "$app"
fi
codesign --verify --strict "$app"

# The disk image: the app beside a link to Applications, to drag it onto.
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
hdiutil create -quiet -volname "Rtveli" -srcfolder "$stage" -ov -format UDZO "$out/Rtveli.dmg"
if [ -n "${MACOS_SIGN_IDENTITY:-}" ]; then
  codesign --force --timestamp --sign "$MACOS_SIGN_IDENTITY" "$out/Rtveli.dmg"
fi

echo "Rtveli $version: $app and $out/Rtveli.dmg"
