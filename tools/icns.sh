#!/usr/bin/env sh
# Make the Mac app's icon, deploy/macos/Rtveli.icns, from assets/logo/rtveli-app-icon.svg. Run it
# on a Mac after the SVG changes, and commit the result: the release builds don't make it again.
set -eu
cd "$(dirname "$0")/.."

svg=assets/logo/rtveli-app-icon.svg
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
set_dir="$work/Rtveli.iconset"
mkdir "$set_dir"

for size in 16 32 128 256 512; do
  sips -s format png -Z "$size" "$svg" --out "$set_dir/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -s format png -Z "$double" "$svg" --out "$set_dir/icon_${size}x${size}@2x.png" >/dev/null
done

iconutil -c icns "$set_dir" -o deploy/macos/Rtveli.icns
echo "Wrote deploy/macos/Rtveli.icns"
