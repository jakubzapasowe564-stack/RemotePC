#!/usr/bin/env bash
set -euo pipefail
image=$(realpath "$1")
temp=$(mktemp -d)
trap 'rm -rf -- "$temp"' EXIT
export HOME="$temp/home" XDG_DATA_HOME="$temp/data" XDG_STATE_HOME="$temp/state" XDG_CONFIG_HOME="$temp/config"
mkdir -p "$HOME"
"$image" --appimage-extract-and-run --install-only
target="$XDG_DATA_HOME/remotepc/RemotePC.AppImage"
test -x "$target"
cmp "$image" "$target"
grep -F "Exec=\"$target\" --appimage-extract-and-run" "$XDG_DATA_HOME/applications/pl.remotepc.Host.desktop"
grep -F "Exec=\"$target\" --appimage-extract-and-run --autostart" "$XDG_CONFIG_HOME/autostart/pl.remotepc.Host.desktop"
test -f "$XDG_DATA_HOME/icons/hicolor/scalable/apps/pl.remotepc.Host.svg"
"$target" --appimage-extract-and-run --self-test
"$image" --appimage-extract-and-run --install-only
cmp "$image" "$target"
# Explicit replacement supports migration from 2.1.0 without credentials.
printf old > "$target"
"$image" --appimage-extract-and-run --replace-installed --install-only
cmp "$image" "$target"
