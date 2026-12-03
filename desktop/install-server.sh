#!/usr/bin/env bash
set -euo pipefail

src=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
if (( EUID == 0 )); then printf '%s\n' 'Uruchom instalator z konta użytkownika serwera.'; exit 1; fi
for bin in python3 openssl systemctl journalctl; do
    command -v "$bin" >/dev/null || { printf 'Brakuje polecenia %s\n' "$bin"; exit 1; }
done
config_dir="${XDG_CONFIG_HOME:-$HOME/.config}"
install -d -m 700 ~/.local/share/remotepc-server ~/.local/bin "$config_dir/systemd/user"
install -m 600 "$src/backend.py" "$src/hardware.py" "$src/server_agent.py" ~/.local/share/remotepc-server/
cat > ~/.local/bin/remotepc-server <<'EOF'
#!/bin/sh
exec /usr/bin/python3 "$HOME/.local/share/remotepc-server/server_agent.py" "$@"
EOF
chmod 700 ~/.local/bin/remotepc-server
cat > "$config_dir/systemd/user/remotepc-server.service" <<'EOF'
[Unit]
Description=RemotePC Server
[Service]
Type=notify
ExecStart=/usr/bin/python3 %h/.local/share/remotepc-server/server_agent.py run
Restart=on-failure
TimeoutStartSec=15
UMask=0077
NoNewPrivileges=yes
[Install]
WantedBy=default.target
EOF
if [[ ! -e "$config_dir/remotepc-server.json" ]]; then
    install -m 600 "$src/server.example.json" "$config_dir/remotepc-server.json"
fi
systemctl --user daemon-reload
systemctl --user enable remotepc-server.service
systemctl --user restart remotepc-server.service
printf 'Wygeneruj kod poleceniem: ~/.local/bin/remotepc-server pair\n'
