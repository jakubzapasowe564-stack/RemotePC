#!/usr/bin/env bash
set -euo pipefail

repo=jakubzapasowe564-stack/RemotePC
mode=${1:-}
if [[ $# != 1 || ( "$mode" != server && "$mode" != desktop ) ]]; then
    printf '%s\n' 'Użycie: remotepc-update server | desktop' >&2
    exit 2
fi
if (( EUID == 0 )); then
    printf '%s\n' 'Uruchom instalator z konta użytkownika RemotePC.' >&2
    exit 1
fi
for tool in gh python3 flock; do
    command -v "$tool" >/dev/null || { printf 'Brakuje polecenia %s.\n' "$tool" >&2; exit 1; }
done
state="${XDG_STATE_HOME:-$HOME/.local/state}/remotepc-updater"
install -d -m 700 "$state" "$HOME/.local/bin"
exec 9>"$state/lock"
flock 9
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
tag=$(gh api "repos/$repo/releases/latest" --jq .tag_name)
if [[ ! "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    printf '%s\n' 'GitHub nie zwrócił prawidłowej wersji RemotePC.' >&2
    exit 1
fi
archive="RemotePC-Linux-${tag#v}.zip"
gh release download "$tag" --repo "$repo" --dir "$tmp" --pattern 'remotepc-release.json' --pattern "$archive"
version_code=$(python3 - "$tmp" "$tag" "$archive" <<'PY'
from pathlib import Path
import hashlib
import json
import stat
import sys
import zipfile

directory, tag, filename = Path(sys.argv[1]), sys.argv[2], sys.argv[3]
manifest = directory / "remotepc-release.json"
if manifest.stat().st_size > 16384:
    raise SystemExit("Manifest jest za duży.")
release = json.loads(manifest.read_text())
bundle = directory / filename
limit = 64 * 1024 * 1024
size = bundle.stat().st_size
digest = hashlib.sha256()
if 0 < size <= limit:
    with bundle.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
if (release.get("tag") != tag or release.get("version_name") != tag[1:] or release.get("linux_path") != filename
        or type(release.get("version_code")) is not int or release["version_code"] <= 0
        or not 0 < size <= limit or release.get("linux_size_bytes") != size
        or release.get("linux_sha256") != digest.hexdigest()):
    raise SystemExit("Nie zgadza się rozmiar, suma kontrolna lub wersja pakietu Linux.")
base = {"install.sh", "icon.svg", "install-server.sh", "server.example.json", "README.md", "remotepc-install.sh"}
legacy = base | {"backend.py", "desktop_actions.py", "tasks.py", "hardware.py", "input_portal.py",
                 "remotepc.py", "server_agent.py"}
native = base | {"remotepc-desktop", "remotepc-server"}
allowed = [{"RemotePC-Linux/" + name for name in layout} for layout in (legacy, native)]
with zipfile.ZipFile(bundle) as archive:
    entries = archive.infolist()
    names = {item.filename for item in entries}
    if (names not in allowed or len(entries) != len(names)
            or sum(item.file_size for item in entries) > 2 * limit
            or any(stat.S_ISLNK(item.external_attr >> 16) for item in entries)):
        raise SystemExit("Pakiet Linux ma nieprawidłową zawartość.")
    archive.extractall(directory)
print(release["version_code"])
PY
)
installed=0
marker="$state/$mode"
if [[ -f "$marker" ]]; then
    read -r installed < "$marker"
    [[ "$installed" =~ ^[0-9]+$ ]] || installed=0
fi
if (( version_code < installed )); then
    printf '%s\n' 'Zainstalowana wersja jest nowsza od wydania na GitHubie.' >&2
    exit 1
fi
if (( version_code == installed )); then
    printf 'RemotePC %s jest aktualny.\n' "${tag#v}"
    exit 0
fi
root="$tmp/RemotePC-Linux"
if [[ "$mode" == server ]]; then
    bash "$root/install-server.sh" 9>&-
else
    bash "$root/install.sh" 9>&-
fi
install -m 755 "$root/remotepc-install.sh" "$HOME/.local/bin/remotepc-update.new"
mv -f -- "$HOME/.local/bin/remotepc-update.new" "$HOME/.local/bin/remotepc-update"
printf '%s\n' "$version_code" > "$marker.new"
mv -f -- "$marker.new" "$marker"
printf 'Zainstalowano RemotePC %s (%s).\n' "${tag#v}" "$mode"
