"""Build a single Linux AppImage or prepare the release manifest for signed APK + AppImage."""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

PROJECT = Path(__file__).resolve().parents[1]


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def release_version():
    gradle = (PROJECT / "app/build.gradle").read_text()
    version = re.search(r"versionName '(\d+\.\d+\.\d+)'", gradle)[1]
    code = int(re.search(r"versionCode (\d+)", gradle)[1])
    if (PROJECT / "release/version.txt").read_text().strip() != version:
        raise SystemExit("Niespójna wersja Androida i Linuksa.")
    return version, code


def package_linux(destination):
    version, _ = release_version()
    destination = destination.resolve()
    destination.mkdir(parents=True, exist_ok=True)
    root = PROJECT / "linux/desktop"
    target = root / "target"
    subprocess.run(
        ["cargo", "build", "--release", "--locked", "--manifest-path", str(root / "Cargo.toml"),
         "--target-dir", str(target), "--bin", "remotepc-desktop"],
        check=True,
    )
    output = destination / f"RemotePC-{version}-x86_64.AppImage"
    with tempfile.TemporaryDirectory() as directory:
        appdir = Path(directory) / "RemotePC.AppDir"
        binary = appdir / "usr/bin/remotepc-desktop"
        binary.parent.mkdir(parents=True)
        shutil.copy2(target / "release/remotepc-desktop", binary)
        for name in ("AppRun", "pl.remotepc.Host.desktop"):
            shutil.copy2(PROJECT / "release/appimage" / name, appdir / name)
        (appdir / "AppRun").chmod(0o755)
        shutil.copy2(PROJECT / "desktop/icon.svg", appdir / "pl.remotepc.Host.svg")
        (appdir / ".DirIcon").symlink_to("pl.remotepc.Host.svg")
        tool = os.environ.get("APPIMAGETOOL", "appimagetool")
        command = [tool, "--appimage-extract-and-run", "--no-appstream"]
        if runtime := os.environ.get("APPIMAGE_RUNTIME"):
            command.extend(["--runtime-file", runtime])
        subprocess.run(command + [str(appdir), str(output)],
                       env={**os.environ, "ARCH": "x86_64", "VERSION": version}, check=True)
    subprocess.run([str(output), "--appimage-extract-and-run", "--self-test"], check=True)
    return output


def manifest(apk, image, destination):
    version, code = release_version()
    if not apk.is_file() or apk.name != f"RemotePC-{version}.apk":
        raise SystemExit(f"Podaj podpisany plik RemotePC-{version}.apk.")
    if not image.is_file() or image.name != f"RemotePC-{version}-x86_64.AppImage":
        raise SystemExit("Podaj gotowy AppImage z tej samej wersji.")
    with image.open("rb") as stream:
        header = stream.read(11)
    if header[:4] != b"\x7fELF" or header[8:11] != b"AI\x02":
        raise SystemExit("Nieprawidłowy AppImage.")
    destination.mkdir(parents=True, exist_ok=True)
    summary = {
        "tag": "v" + version, "version_name": version, "version_code": code,
        "apk_path": apk.name, "size_bytes": apk.stat().st_size, "sha256": sha256(apk),
        "linux_path": image.name, "linux_size_bytes": image.stat().st_size, "linux_sha256": sha256(image),
    }
    (destination / "remotepc-release.json").write_text(json.dumps(summary, indent=2) + "\n")


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--linux-only":
        package_linux(Path(sys.argv[2]))
    elif len(sys.argv) == 4:
        manifest(Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3]))
    else:
        raise SystemExit("Użycie: package.py --linux-only KATALOG lub package.py PODPISANY_APK APPIMAGE KATALOG")
