#!/usr/bin/env bash
set -euo pipefail
if (( EUID == 0 )); then echo 'Uruchom instalator jako użytkownik sesji KDE.' >&2; exit 1; fi
if ! /usr/bin/python3 -c 'from PySide6.QtWidgets import QApplication; from dbus_next.aio import MessageBus; from gi.repository import Gio' ||
   ! command -v wl-copy >/dev/null || ! command -v gtk-launch >/dev/null || ! command -v openssl >/dev/null || ! command -v lspci >/dev/null || ! test -x /usr/sbin/dmidecode; then
    sudo dnf install python3-pyside6 python3-dbus-next wl-clipboard gtk3 openssl python3-gobject pciutils dmidecode
fi
root="$(cd -- "$(dirname -- "$0")" && pwd)"
dest="${XDG_DATA_HOME:-$HOME/.local/share}/remotepc"
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
auto="${XDG_CONFIG_HOME:-$HOME/.config}/autostart"
install -d -m 755 "$dest" "$apps" "$auto"
for file in backend.py desktop_actions.py tasks.py hardware.py input_portal.py remotepc.py icon.svg; do
    install -m 644 "$root/$file" "$dest/$file.new"
    mv -f "$dest/$file.new" "$dest/$file"
done
/usr/bin/python3 - "$dest" "$apps" "$auto" <<'PY'
from pathlib import Path
import sys
dest,apps,auto=map(Path,sys.argv[1:])
def quote(p):
    return '"'+str(p).replace('\\','\\\\').replace('"','\\"').replace('%','%%').replace('$','\\$').replace(chr(96),'\\'+chr(96))+'"'
for folder,extra in [(apps,''),(auto,' --autostart')]:
    content='[Desktop Entry]\nType=Application\nName=RemotePC\nComment=Połączenie z telefonem w sieci lokalnej\n'
    content+='Exec=/usr/bin/python3 '+quote(dest/'remotepc.py')+extra+'\nIcon='+str(dest/'icon.svg')+'\nTerminal=false\nCategories=Network;Utility;\n'
    (folder/'pl.remotepc.Host.desktop').write_text(content)
PY
state="${XDG_STATE_HOME:-$HOME/.local/state}/remotepc"
install -d -m 700 "$state"
# Restart only the running instance of this installation, preserving its pairing and preferences.
/usr/bin/python3 - "$dest/remotepc.py" <<'PY_RESTART'
import os, select, signal, sys
from pathlib import Path
script = os.fsencode(sys.argv[1])
for path in Path('/proc').iterdir():
    if not path.name.isdecimal():
        continue
    try:
        if path.stat().st_uid != os.getuid():
            continue
        fd = os.pidfd_open(int(path.name))
        try:
            args = (path/'cmdline').read_bytes().split(b'\0')
            if len(args)>1 and args[0]==b'/usr/bin/python3' and args[1]==script:
                signal.pidfd_send_signal(fd,signal.SIGTERM)
                waiter=select.poll();waiter.register(fd,select.POLLIN)
                if not waiter.poll(4500):
                    print('Zakończ poprzednie RemotePC z zasobnika i uruchom je ponownie z menu.')
        finally:
            os.close(fd)
    except OSError:
        continue
PY_RESTART
nohup /usr/bin/python3 "$dest/remotepc.py" </dev/null >>"$state/start.log" 2>&1 &
echo 'RemotePC jest w menu aplikacji. Uruchamia się także po zalogowaniu do KDE.'
