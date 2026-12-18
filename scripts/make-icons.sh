#!/usr/bin/env bash
# Renders the app icons from packaging/icon/*.svg: icon.png (512 px, window and Linux/macOS packages) and
# icon.ico (Windows: 16-48 px from the small variant, 64-256 px from the large one).
# Usage: scripts/make-icons.sh [OUT_DIR]   (default: the app's assets folder)
# Needs ImageMagick 7 (`magick`) with SVG support through librsvg.
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-crates/oxigit-app/assets}
large=packaging/icon/gitout.svg
small=packaging/icon/gitout-small.svg
command -v magick >/dev/null || { echo "make-icons: ImageMagick 7 (magick) is required" >&2; exit 1; }
mkdir -p "$out"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

render() { # svg size file
    magick -background none -density 384 "$1" -resize "$2x$2" "PNG32:$3"
}
render "$large" 512 "$out/icon.png"
pngs=()
for s in 16 24 32 48; do render "$small" "$s" "$tmp/$s.png"; pngs+=("$tmp/$s.png"); done
for s in 64 128 256; do render "$large" "$s" "$tmp/$s.png"; pngs+=("$tmp/$s.png"); done
magick "${pngs[@]}" "$out/icon.ico"
echo "wrote $out/icon.png and $out/icon.ico"
