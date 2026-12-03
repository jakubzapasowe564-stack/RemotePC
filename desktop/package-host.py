import base64,io,tarfile
from pathlib import Path
root=Path(__file__).resolve().parent
items=['backend.py','desktop_actions.py','tasks.py','hardware.py','input_portal.py','remotepc.py','install.sh','icon.svg']
buffer=io.BytesIO()
with tarfile.open(fileobj=buffer,mode='w:gz') as arc:
    for name in items: arc.add(root/name,arcname=name)
out=Path('RemotePC-Fedora-1.4.0.run')
data=base64.encodebytes(buffer.getvalue()).decode()
out.write_text("""#!/usr/bin/env bash
set -euo pipefail
workdir="$(mktemp -d)"
trap 'rm -rf -- "$workdir"' EXIT
base64 -d <<'REMOTEPC_ARCHIVE' | tar -xz -C "$workdir"
"""+data+"""REMOTEPC_ARCHIVE
if [[ "${1:-}" == --extract ]]; then
    mkdir -p -- "${2:?Podaj katalog docelowy}"
    cp -a -- "$workdir/." "$2/"
else
    bash "$workdir/install.sh"
fi
""")
out.chmod(0o755)
