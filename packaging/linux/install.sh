#!/bin/sh
# Installs Gitout for the current user into ~/.local (no root needed).
# Uninstall: rm ~/.local/bin/gitout ~/.local/share/applications/gitout.desktop ~/.local/share/icons/hicolor/512x512/apps/gitout.png
set -eu
here=$(cd "$(dirname "$0")" && pwd)
prefix=${PREFIX:-$HOME/.local}
install -Dm755 "$here/gitout" "$prefix/bin/gitout"
install -Dm644 "$here/gitout.png" "$prefix/share/icons/hicolor/512x512/apps/gitout.png"
sed "s|^Exec=gitout|Exec=$prefix/bin/gitout|" "$here/gitout.desktop" > "$here/.gitout.desktop.tmp"
install -Dm644 "$here/.gitout.desktop.tmp" "$prefix/share/applications/gitout.desktop"
rm -f "$here/.gitout.desktop.tmp"
# Gitout was called Oxigit: remove an install of the old name (settings are copied over on first start)
rm -f "$prefix/bin/oxigit" "$prefix/share/applications/oxigit.desktop" \
    "$prefix/share/icons/hicolor/512x512/apps/oxigit.png"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$prefix/share/applications" || true
echo "Installed to $prefix/bin/gitout"
