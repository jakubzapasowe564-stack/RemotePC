"""Package an already signed APK and the matching Linux release."""
import hashlib
import json
from pathlib import Path
import re
import sys
import zipfile

PROJECT = Path(__file__).resolve().parents[1]
DESKTOP_FILES = (
    "backend.py", "desktop_actions.py", "tasks.py", "hardware.py", "input_portal.py",
    "remotepc.py", "install.sh", "icon.svg", "server_agent.py", "install-server.sh",
    "server.example.json",
)


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def package(apk, destination):
    gradle = (PROJECT / "app/build.gradle").read_text()
    version = re.search(r"versionName '(\d+\.\d+\.\d+)'", gradle)[1]
    code = int(re.search(r"versionCode (\d+)", gradle)[1])
    if not apk.is_file() or apk.name != f"RemotePC-{version}.apk":
        raise SystemExit(f"Podaj podpisany plik RemotePC-{version}.apk.")
    destination.mkdir(parents=True, exist_ok=True)
    linux = destination / f"RemotePC-Linux-{version}.zip"
    installer = PROJECT / "release/remotepc-install.sh"
    with zipfile.ZipFile(linux, "w", zipfile.ZIP_DEFLATED) as archive:
        for name in DESKTOP_FILES:
            archive.write(PROJECT / "desktop" / name, "RemotePC-Linux/" + name)
        archive.write(PROJECT / "README.md", "RemotePC-Linux/README.md")
        archive.write(installer, "RemotePC-Linux/remotepc-install.sh")
    (destination / installer.name).write_bytes(installer.read_bytes())
    summary = {
        "tag": "v" + version, "version_name": version, "version_code": code,
        "apk_path": apk.name, "size_bytes": apk.stat().st_size, "sha256": sha256(apk),
        "linux_path": linux.name, "linux_size_bytes": linux.stat().st_size, "linux_sha256": sha256(linux),
    }
    (destination / "remotepc-release.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(summary["tag"], summary["apk_path"], summary["linux_path"])


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("Użycie: python3 release/package.py PODPISANY_APK KATALOG_WYNIKOWY")
    package(Path(sys.argv[1]), Path(sys.argv[2]))
