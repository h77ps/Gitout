#!/usr/bin/env bash
# Builds dist/oxigit-<version>-macos-universal.zip (Oxigit.app for Apple silicon and Intel).
# Run on a Mac with Rust (rustup) and the Xcode command line tools installed.
# The app is ad-hoc signed, not notarized: users open it the first time with right-click > Open.
set -euo pipefail
cd "$(dirname "$0")/.."
[ "$(uname)" = Darwin ] || { echo "run this on macOS" >&2; exit 1; }

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
dist=dist
mkdir -p "$dist"
export MACOSX_DEPLOYMENT_TARGET=11.0

for t in aarch64-apple-darwin x86_64-apple-darwin; do
    rustup target add "$t" >/dev/null
    cargo build --release --locked -p oxigit --target "$t"
done

app="$dist/Oxigit.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/oxigit" \
    target/aarch64-apple-darwin/release/oxigit target/x86_64-apple-darwin/release/oxigit
sed "s/@VERSION@/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"

# Icon: build an .icns from the 512px PNG.
iconset=$(mktemp -d)/oxigit.iconset
mkdir -p "$iconset"
src=crates/oxigit-app/assets/icon.png
for s in 16 32 128 256; do
    sips -z $s $s "$src" --out "$iconset/icon_${s}x${s}.png" >/dev/null
    sips -z $((s * 2)) $((s * 2)) "$src" --out "$iconset/icon_${s}x${s}@2x.png" >/dev/null
done
cp "$src" "$iconset/icon_512x512.png"
iconutil -c icns "$iconset" -o "$app/Contents/Resources/oxigit.icns"

# Ad-hoc signature: required for the arm64 slice to launch after lipo/bundling.
codesign --force --deep --sign - "$app"

name="oxigit-$version-macos-universal"
cp README.md LICENSE-MIT LICENSE-APACHE THIRD_PARTY_NOTICES.md "$dist/"
rm -f "$dist/$name.zip"
(cd "$dist" && ditto -c -k --keepParent Oxigit.app "$name.zip" && zip -q "$name.zip" README.md LICENSE-MIT LICENSE-APACHE THIRD_PARTY_NOTICES.md)
rm -rf "$app" "$dist/README.md" "$dist/LICENSE-MIT" "$dist/LICENSE-APACHE" "$dist/THIRD_PARTY_NOTICES.md"
(cd "$dist" && shasum -a 256 "$name.zip")
echo "built $dist/$name.zip"
