#!/usr/bin/env bash
set -euo pipefail

src=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
if (( EUID == 0 )); then
    printf '%s\n' 'Uruchom instalator jako użytkownik sesji KDE.' >&2
    exit 1
fi

x11_dependencies=()
if [[ ${XDG_SESSION_TYPE:-} == x11 ]] &&
   ! /usr/sbin/ldconfig -p | grep -F 'libxkbcommon-x11.so.0' >/dev/null; then
    x11_dependencies=(libxkbcommon-x11)
fi
if ! command -v wl-copy >/dev/null || ! command -v gtk-launch >/dev/null ||
   ! command -v fc-match >/dev/null || (( ${#x11_dependencies[@]} > 0 )) ||
   ! command -v kdialog >/dev/null || ! command -v lspci >/dev/null || ! test -x /usr/sbin/dmidecode; then
    sudo dnf install wl-clipboard gtk3 kdialog pciutils dmidecode fontconfig libxkbcommon "${x11_dependencies[@]}"
fi

binary="$src/remotepc-desktop"
icon="$src/icon.svg"
if [[ ! -f "$binary" ]]; then
    crate="$src/../linux/desktop"
    cargo build --locked --release --manifest-path "$crate/Cargo.toml" --target-dir "$crate/target"
    binary="$crate/target/release/remotepc-desktop"
fi

data_dir=${XDG_DATA_HOME:-"$HOME/.local/share"}
dest="$data_dir/remotepc"
icons="$data_dir/icons/hicolor/scalable/apps"
state="${XDG_STATE_HOME:-"$HOME/.local/state"}/remotepc"
install -d -m 755 "$dest" "$icons"
install -d -m 700 "$state"
temporary=$(mktemp "$dest/.remotepc-desktop.XXXXXX")
trap 'rm -f -- "$temporary"' EXIT
install -m 755 "$binary" "$temporary"
"$temporary" --stop-installed "$dest"
"$temporary" --install-shortcuts "$dest"
install -m 644 "$icon" "$icons/pl.remotepc.Host.svg"
mv -f -- "$temporary" "$dest/remotepc-desktop"
nohup "$dest/remotepc-desktop" </dev/null >>"$state/start.log" 2>&1 &
printf '%s\n' 'RemotePC jest w menu aplikacji. Uruchamia się także po zalogowaniu do KDE.'
