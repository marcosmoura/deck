#!/bin/sh
# Builds Deck.app into a directory: `packaging/macos/build.sh <dir>` writes <dir>/Deck.app.
# macOS only; needs swiftc (Xcode's command-line tools), sips and iconutil. The app is
# signed ad hoc, for this Mac.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
out=${1:?usage: build.sh <dir>}
app="$out/Deck.app"

if [ "$(uname)" != Darwin ]; then
    echo "Deck.app is macOS only" >&2
    exit 1
fi
if ! command -v swiftc >/dev/null 2>&1; then
    echo "swiftc not found: install Xcode's command-line tools (xcode-select --install)" >&2
    exit 1
fi

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$here/../../Cargo.toml" | head -n 1)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$work/Deck.iconset"

swiftc -O -target "$(uname -m)-apple-macos13" -module-cache-path "$work/cache" -o "$app/Contents/MacOS/Deck" "$here/Deck.swift"
sed "s/@VERSION@/$version/g" "$here/Info.plist" >"$app/Contents/Info.plist"

for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$here/Deck.png" --out "$work/Deck.iconset/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" "$here/Deck.png" --out "$work/Deck.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns -o "$app/Contents/Resources/Deck.icns" "$work/Deck.iconset"

codesign --force --sign - "$app"
echo "built $app"
