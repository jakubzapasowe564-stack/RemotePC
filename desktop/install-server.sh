#!/usr/bin/env bash
set -euo pipefail

src=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
if (( EUID == 0 )); then
    printf '%s\n' 'Uruchom instalator z konta użytkownika serwera.' >&2
    exit 1
fi
if ! systemctl --user show-environment >/dev/null; then
    printf '%s\n' 'Do instalacji potrzebna jest sesja systemd użytkownika.' >&2
    exit 1
fi

binary="$src/remotepc-server"
example="$src/server.example.json"
if [[ ! -f "$binary" ]]; then
    crate="$src/../linux/host"
    cargo build --locked --release --manifest-path "$crate/Cargo.toml" --target-dir "$crate/target"
    binary="$crate/target/release/remotepc-server"
fi
config_dir=${XDG_CONFIG_HOME:-"$HOME/.config"}
install -d -m 700 "$HOME/.local/bin" "$config_dir/systemd/user"

binary_tmp=$(mktemp "$HOME/.local/bin/.remotepc-server.XXXXXX")
unit_tmp=$(mktemp "$config_dir/systemd/user/.remotepc-server.XXXXXX")
trap 'rm -f -- "$binary_tmp" "$unit_tmp"' EXIT
install -m 700 "$binary" "$binary_tmp"
cat > "$unit_tmp" <<'UNIT'
[Unit]
Description=RemotePC Server

[Service]
Type=notify
ExecStart=%h/.local/bin/remotepc-server run
Restart=on-failure
TimeoutStartSec=15
UMask=0077
NoNewPrivileges=yes

[Install]
WantedBy=default.target
UNIT
if [[ ! -e "$config_dir/remotepc-server.json" ]]; then
    install -m 600 "$example" "$config_dir/remotepc-server.json"
fi

mv -f -- "$binary_tmp" "$HOME/.local/bin/remotepc-server"
mv -f -- "$unit_tmp" "$config_dir/systemd/user/remotepc-server.service"
systemctl --user daemon-reload
systemctl --user enable remotepc-server.service
systemctl --user restart remotepc-server.service
printf 'Kod parowania: uruchom %s\n' '~/.local/bin/remotepc-server pair'
