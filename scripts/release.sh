#!/usr/bin/env bash
# Builds release archives into dist/: Linux always, Windows when MinGW is installed.
# Usage: scripts/release.sh [linux] [windows]   (default: both)
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
targets=("$@")
[ ${#targets[@]} -eq 0 ] && targets=(linux windows)
dist=dist
mkdir -p "$dist"
docs=(README.md LICENSE-MIT LICENSE-APACHE THIRD_PARTY_NOTICES.md)

# Refresh the attribution files; refuse to release if they were stale, so the tag matches what ships.
# The GitHub release workflow sets SKIP_NOTICES_CHECK=1: the tag was checked here before it was pushed,
# and a fresh machine's cargo cache does not hold every crate's license files.
if [ -z "${SKIP_NOTICES_CHECK:-}" ]; then
    scripts/third_party_notices.py >/dev/null 2>&1
    if ! git diff --quiet -- THIRD_PARTY_NOTICES.md crates/oxigit-app/assets/third_party.txt; then
        echo "THIRD_PARTY_NOTICES.md was out of date and has been regenerated: commit it, then rerun." >&2
        exit 1
    fi
fi

build_linux() {
    cargo build --release --locked -p oxigit
    local name="oxigit-$version-x86_64-linux"
    local stage="$dist/$name"
    rm -rf "$stage" && mkdir -p "$stage"
    cp target/release/oxigit "$stage/"
    cp crates/oxigit-app/assets/icon.png "$stage/oxigit.png"
    cp packaging/linux/oxigit.desktop packaging/linux/install.sh "${docs[@]}" "$stage/"
    tar -C "$dist" -czf "$dist/$name.tar.gz" "$name"
    rm -rf "$stage"
    echo "built $dist/$name.tar.gz"
}

build_windows() {
    if ! command -v x86_64-w64-mingw32-gcc >/dev/null; then
        echo "skipping Windows: install MinGW first (Fedora: sudo dnf install mingw64-gcc mingw64-winpthreads-static;" \
            "Debian/Ubuntu: sudo apt install mingw-w64)" >&2
        return 1
    fi
    rustup target add x86_64-pc-windows-gnu >/dev/null
    cargo build --release --locked -p oxigit --target x86_64-pc-windows-gnu
    local name="oxigit-$version-x86_64-windows"
    local stage="$dist/$name"
    rm -rf "$stage" && mkdir -p "$stage"
    cp target/x86_64-pc-windows-gnu/release/oxigit.exe "$stage/"
    cp "${docs[@]}" "$stage/"
    rm -f "$dist/$name.zip"
    (cd "$dist" && zip -qr "$name.zip" "$name")
    rm -rf "$stage"
    echo "built $dist/$name.zip"
}

status=0
for t in "${targets[@]}"; do
    case "$t" in
        linux) build_linux ;;
        windows) build_windows || status=1 ;;
        *) echo "unknown target: $t (linux, windows; macOS: scripts/release-macos.sh on a Mac)" >&2; exit 2 ;;
    esac
done
# Checksums for every archive of this version in dist/ (rerun after copying in the macOS zip).
(cd "$dist" && shopt -s nullglob && files=(oxigit-"$version"-*.tar.gz oxigit-"$version"-*.zip) \
    && [ ${#files[@]} -gt 0 ] && sha256sum "${files[@]}" > SHA256SUMS.txt && echo "wrote $dist/SHA256SUMS.txt")
exit $status
