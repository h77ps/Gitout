#!/usr/bin/env bash
# Renders the README screenshots into docs/screenshots/: builds the demo repositories (demo.sh), then
# runs the ignored test that drives Gitout without a window (crates/gitout-app/src/screenshots.rs).
# Needs a Vulkan driver; Mesa's software one (lavapipe) is enough. Uses no settings or git config of yours.
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
scripts/screenshots/demo.sh "$work/demo" >/dev/null
out=docs/screenshots
mkdir -p "$out"
GIT_CONFIG_GLOBAL="$work/demo/gitconfig" GIT_CONFIG_NOSYSTEM=1 \
    XDG_DATA_HOME="$work/data" XDG_CONFIG_HOME="$work/config" \
    GITOUT_DEMO="$work/demo" GITOUT_SHOTS="$work/shots" \
    cargo test -q -p gitout readme_screenshots -- --ignored --nocapture
# smaller files: fewer colours (the UI has few) and no metadata
for f in "$work"/shots/*.png; do
    magick "$f" -strip -colors 256 -define png:compression-level=9 "$out/$(basename "$f")"
done
ls -l "$out"
