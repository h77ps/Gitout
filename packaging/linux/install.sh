#!/bin/sh
# Installs Oxigit for the current user into ~/.local (no root needed).
# Uninstall: rm ~/.local/bin/oxigit ~/.local/share/applications/oxigit.desktop ~/.local/share/icons/hicolor/512x512/apps/oxigit.png
set -eu
here=$(cd "$(dirname "$0")" && pwd)
prefix=${PREFIX:-$HOME/.local}
install -Dm755 "$here/oxigit" "$prefix/bin/oxigit"
install -Dm644 "$here/oxigit.png" "$prefix/share/icons/hicolor/512x512/apps/oxigit.png"
sed "s|^Exec=oxigit|Exec=$prefix/bin/oxigit|" "$here/oxigit.desktop" > "$here/.oxigit.desktop.tmp"
install -Dm644 "$here/.oxigit.desktop.tmp" "$prefix/share/applications/oxigit.desktop"
rm -f "$here/.oxigit.desktop.tmp"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$prefix/share/applications" || true
echo "Installed to $prefix/bin/oxigit"
