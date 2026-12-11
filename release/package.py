"""Package an already signed APK and the matching Linux release."""
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import zipfile

PROJECT = Path(__file__).resolve().parents[1]
LINUX_FILES = {
    "install.sh": "desktop/install.sh",
    "install-server.sh": "desktop/install-server.sh",
    "icon.svg": "desktop/icon.svg",
    "server.example.json": "desktop/server.example.json",
    "README.md": "README.md",
    "remotepc-install.sh": "release/remotepc-install.sh",
}
AGENTS = {
    "remotepc-desktop": "linux/desktop",
    "remotepc-server": "linux/host",
}


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()

def build_agents():
    files = {}
    for binary, crate in AGENTS.items():
        root = PROJECT / crate
        target = root / "target"
        subprocess.run(
            ["cargo", "build", "--release", "--locked", "--manifest-path", str(root / "Cargo.toml"),
             "--target-dir", str(target), "--bin", binary],
            check=True,
        )
        files[binary] = target / "release" / binary
    return files


def release_version():
    gradle = (PROJECT / "app/build.gradle").read_text()
    version = re.search(r"versionName '(\d+\.\d+\.\d+)'", gradle)[1]
    code = int(re.search(r"versionCode (\d+)", gradle)[1])
    return version, code


def package_linux(destination):
    version, _ = release_version()
    destination.mkdir(parents=True, exist_ok=True)
    linux = destination / f"RemotePC-Linux-{version}.zip"
    installer = PROJECT / "release/remotepc-install.sh"
    files = {name: PROJECT / path for name, path in LINUX_FILES.items()}
    files.update(build_agents())
    with zipfile.ZipFile(linux, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, source in files.items():
            archive.write(source, "RemotePC-Linux/" + name)
    (destination / installer.name).write_bytes(installer.read_bytes())
    return linux


def package(apk, destination):
    version, code = release_version()
    if not apk.is_file() or apk.name != f"RemotePC-{version}.apk":
        raise SystemExit(f"Podaj podpisany plik RemotePC-{version}.apk.")
    linux = package_linux(destination)
    summary = {
        "tag": "v" + version, "version_name": version, "version_code": code,
        "apk_path": apk.name, "size_bytes": apk.stat().st_size, "sha256": sha256(apk),
        "linux_path": linux.name, "linux_size_bytes": linux.stat().st_size, "linux_sha256": sha256(linux),
    }
    (destination / "remotepc-release.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(summary["tag"], summary["apk_path"], summary["linux_path"])


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("Użycie: python3 release/package.py PODPISANY_APK|--linux-only KATALOG_WYNIKOWY")
    if sys.argv[1] == "--linux-only":
        package_linux(Path(sys.argv[2]))
    else:
        package(Path(sys.argv[1]), Path(sys.argv[2]))
