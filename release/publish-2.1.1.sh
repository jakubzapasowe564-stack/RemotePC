#!/usr/bin/env bash
set -euo pipefail
umask 077

repo=jakubzapasowe564-stack/RemotePC
channel=jakubzapasowe564-stack/RemotePC-Releases
version=2.1.1
tag=v$version
previous_tag=v2.1.0
version_code=15

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

for tool in gh python3 sha256sum curl; do
    command -v "$tool" >/dev/null || fail "Brakuje polecenia $tool."
done
(( $# <= 1 )) || fail "Użycie: bash $0 [ścieżka do RemotePC-release.p12]"
keystore=${1:-"$HOME/Documents/Codex/2026-12-03/new-chat-2/signing/RemotePC-release.p12"}

if ! gh auth status --hostname github.com >/dev/null 2>&1; then
    gh auth login --hostname github.com --web --git-protocol https
fi
latest=$(gh api "repos/$repo/releases/latest" --jq .tag_name)
if [[ "$latest" == "$tag" ]]; then
    [[ $(gh api "repos/$channel/releases/latest" --jq .tag_name) == "$tag" ]] ||
        fail 'Wersja jest w prywatnym repozytorium, ale brakuje jej w kanale publicznym.'
    gh release view "$tag" -R "$channel" --json url --jq .url
    exit 0
fi
[[ "$latest" == "$previous_tag" ]] || fail "Nieoczekiwane najnowsze wydanie: $latest"
[[ -r "$keystore" ]] || fail "Brakuje klucza wydania: $keystore"

# Use the draft target, so documentation-only commits do not invalidate the tested build.
commit=$(gh release view "$tag" -R "$repo" --json targetCommitish --jq .targetCommitish 2>/dev/null ||
    gh api "repos/$repo/branches/main" --jq .commit.sha)
[[ "$commit" =~ ^[0-9a-f]{40}$ ]] || fail "Szkic wydania nie wskazuje konkretnego commitu."
run=$(gh run list -R "$repo" --workflow prepare-release.yml --branch main --commit "$commit" \
    --limit 10 --json databaseId --jq '.[0].databaseId // empty')
[[ "$run" =~ ^[0-9]+$ ]] || fail 'Nie znaleziono przebiegu budowania 2.1.1.'
gh run watch "$run" -R "$repo" --exit-status
actual_head=$(gh run view "$run" -R "$repo" --json headSha --jq .headSha)
[[ "$actual_head" == "$commit" ]] || fail 'Przebieg CI wskazuje na inny commit.'
[[ $(gh release view "$tag" -R "$repo" --json isDraft --jq .isDraft) == true ]] ||
    fail "Nie udało się potwierdzić szkicu wydania $tag."
[[ $(gh release view "$tag" -R "$repo" --json targetCommitish --jq .targetCommitish) == "$commit" ]] ||
    fail "Szkic $tag wskazuje na inny commit."

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
if ! command -v apksigner >/dev/null || ! command -v zipalign >/dev/null || ! command -v aapt >/dev/null; then
    sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-"$HOME/Android/Sdk"}}
    for candidate in "$sdk"/build-tools/*; do
        if [[ -x "$candidate/apksigner" && -x "$candidate/zipalign" && -x "$candidate/aapt" ]]; then
            build_tools=$candidate
        fi
    done
    if [[ -z ${build_tools:-} ]]; then
        [[ $(uname -m) == x86_64 ]] || fail 'Wskaż Android SDK z Build-Tools w ANDROID_HOME.'
        for tool in curl unzip java; do
            command -v "$tool" >/dev/null || fail "Brakuje polecenia $tool do uruchomienia Build-Tools."
        done
        tools_zip="$work/build-tools.zip"
        tools_hash=bd3a4966912eb8b30ed0d00b0cda6b6543b949d5ffe00bea54c04c81e1561d88
        curl --fail --location --retry 2 -o "$tools_zip" https://dl.google.com/android/repository/build-tools_r35_linux.zip
        printf '%s  %s\n' "$tools_hash" "$tools_zip" | sha256sum --check --status ||
            fail 'Nie zgadza się suma kontrolna Android SDK Build-Tools.'
        unzip -q "$tools_zip" -d "$work/sdk"
        build_tools="$work/sdk/android-15"
    fi
    export PATH="$build_tools:$PATH"
fi

mkdir -p "$work/release" "$work/existing"
gh run download "$run" -R "$repo" -n "RemotePC-$tag-do-podpisania" -D "$work"
gh run download "$run" -R "$repo" -n "RemotePC-$tag-Linux" -D "$work/release"
unsigned="$work/app-release-unsigned.apk"
signed="$work/release/RemotePC-$version.apk"
gh release download "$previous_tag" -R "$repo" -p "RemotePC-${previous_tag#v}.apk" -D "$work"

certificate_digest() {
    LC_ALL=C apksigner verify --print-certs "$1" |
        awk '/^Signer #[0-9]+ certificate SHA-256 digest: / {print $NF}'
}
previous_digest=$(certificate_digest "$work/RemotePC-${previous_tag#v}.apk")
[[ "$previous_digest" =~ ^[[:xdigit:]]{64}$ ]] ||
    fail 'Nie udało się potwierdzić certyfikatu poprzedniego APK.'

existing=$(gh release view "$tag" -R "$repo" --json assets --jq '.assets[].name')
if grep -Fxq -- "RemotePC-$version.apk" <<< "$existing"; then
    gh release download "$tag" -R "$repo" -p "RemotePC-$version.apk" -D "$work/existing"
    cp -- "$work/existing/RemotePC-$version.apk" "$signed"
else
    password_file=${REMOTEPC_PASSWORD_FILE:-"$(dirname -- "$keystore")/keystore.pass"}
    password_options=()
    if [[ -f "$password_file" ]]; then
        [[ -r "$password_file" ]] || fail 'Nie można odczytać lokalnego pliku z hasłem.'
        password_options=(--ks-pass "file:$password_file")
    fi
    zipalign -f 4 "$unsigned" "$work/aligned.apk"
    apksigner sign --ks "$keystore" --ks-key-alias remotepc "${password_options[@]}" \
        --v4-signing-enabled false --out "$signed" "$work/aligned.apk"
fi
signed_digest=$(certificate_digest "$signed")
[[ "$signed_digest" == "$previous_digest" ]] ||
    fail 'Podpis nie odpowiada podpisowi poprzedniego APK.'
zipalign -c 4 "$signed"
badging=$(aapt dump badging "$signed")
grep -Fq "package: name='pl.remotepc.mobile' versionCode='$version_code' versionName='$version'" <<< "$badging" ||
    fail 'APK ma nieprawidłowy identyfikator aplikacji lub numer wersji.'

python3 - "$unsigned" "$work/release" "$version" "$version_code" <<'PY'
from pathlib import Path
import hashlib
import json
import re
import sys
import zipfile

unsigned, destination = Path(sys.argv[1]), Path(sys.argv[2])
version, code = sys.argv[3], int(sys.argv[4])
apk = destination / f"RemotePC-{version}.apk"
linux = destination / f"RemotePC-{version}-x86_64.AppImage"

def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()

def contents(path):
    with zipfile.ZipFile(path) as bundle:
        if len(bundle.namelist()) != len(set(bundle.namelist())):
            raise SystemExit("Powtarzające się wpisy APK.")
        return {
            name: hashlib.sha256(bundle.read(name)).hexdigest()
            for name in bundle.namelist()
            if not re.fullmatch(r"META-INF/(?:MANIFEST\.MF|[^/]+\.(?:SF|RSA|DSA|EC))", name, re.I)
        }

if contents(unsigned) != contents(apk):
    raise SystemExit("Podpisane APK różni się zawartością od artefaktu CI.")
with linux.open("rb") as stream:
    header = stream.read(20)
if (header[:6] != b"\x7fELF\x02\x01" or header[8:11] != b"AI\x02"
        or header[18:20] != b"\x3e\x00" or not 1 <= linux.stat().st_size <= 300 * 1024 * 1024):
    raise SystemExit("Nieprawidłowy Linux x86_64 AppImage.")

manifest = {
    "tag": "v" + version, "version_name": version, "version_code": code,
    "apk_path": apk.name, "size_bytes": apk.stat().st_size, "sha256": sha256(apk),
    "linux_path": linux.name, "linux_size_bytes": linux.stat().st_size, "linux_sha256": sha256(linux),
}
(destination / "remotepc-release.json").write_text(json.dumps(manifest, indent=2) + "\n")
print("Potwierdzono APK, AppImage i manifest.")
PY

for name in "RemotePC-$version.apk" "RemotePC-$version-x86_64.AppImage" remotepc-release.json; do
    if grep -Fxq -- "$name" <<< "$existing"; then
        if [[ ! -f "$work/existing/$name" ]]; then
            gh release download "$tag" -R "$repo" -p "$name" -D "$work/existing"
        fi
        cmp -s -- "$work/release/$name" "$work/existing/$name" ||
            fail "Istniejący plik w szkicu ma inną zawartość: $name"
    else
        gh release upload "$tag" -R "$repo" "$work/release/$name"
    fi
done

# Public binary-only channel: never mirror the private source code.
if ! gh repo view "$channel" --json visibility >/dev/null 2>&1; then
    gh repo create "$channel" --public --add-readme --description "RemotePC — oficjalne pliki instalacyjne i aktualizacje"
fi
[[ $(gh repo view "$channel" --json visibility --jq .visibility) == PUBLIC ]] ||
    fail 'Kanał aktualizacji nie jest publiczny. Nie zmieniam widoczności istniejącego repozytorium.'
if ! gh release view "$tag" -R "$channel" --json url >/dev/null 2>&1; then
    channel_branch=$(gh repo view "$channel" --json defaultBranchRef --jq .defaultBranchRef.name)
    channel_commit=$(gh api "repos/$channel/commits/$channel_branch" --jq .sha)
    gh release view "$tag" -R "$repo" --json body --jq .body > "$work/notes.md"
    gh release create "$tag" -R "$channel" --draft --target "$channel_commit" \
        --title "RemotePC $version" --notes-file "$work/notes.md"
fi
mkdir -p "$work/channel"
channel_assets=$(gh release view "$tag" -R "$channel" --json assets --jq '.assets[].name')
for name in "RemotePC-$version.apk" "RemotePC-$version-x86_64.AppImage" remotepc-release.json; do
    if grep -Fxq -- "$name" <<< "$channel_assets"; then
        gh release download "$tag" -R "$channel" -p "$name" -D "$work/channel"
        cmp -s -- "$work/release/$name" "$work/channel/$name" ||
            fail "Plik publicznego wydania różni się od sprawdzonego pakietu: $name"
    else
        [[ $(gh release view "$tag" -R "$channel" --json isDraft --jq .isDraft) == true ]] ||
            fail 'Niepełne publiczne wydanie. Nie nadpisuję opublikowanych plików.'
        gh release upload "$tag" -R "$channel" "$work/release/$name"
    fi
done
if [[ $(gh release view "$tag" -R "$channel" --json isDraft --jq .isDraft) == true ]]; then
    gh release edit "$tag" -R "$channel" --draft=false --latest
fi
# Confirm the exact endpoint the two installed apps will use, WITHOUT authentication.
for name in remotepc-release.json "RemotePC-$version.apk" "RemotePC-$version-x86_64.AppImage"; do
    curl --disable --fail --silent --show-error --location --retry 2 --proto '=https' --proto-redir '=https' \
        "https://github.com/$channel/releases/latest/download/$name" -o "$work/public-$name"
    cmp -s -- "$work/public-$name" "$work/release/$name" ||
        fail "Anonimowe pobranie zwróciło inny plik: $name"
done

[[ $(gh api "repos/$repo/releases/latest" --jq .tag_name) == "$previous_tag" ]] ||
    fail 'Najnowsze wydanie zmieniło się w czasie przygotowywania paczki.'
gh release edit "$tag" -R "$repo" --draft=false --latest
[[ $(gh api "repos/$repo/releases/latest" --jq .tag_name) == "$tag" ]] ||
    fail "GitHub nie wskazuje $tag jako najnowszego wydania."
gh release view "$tag" -R "$channel" --json url --jq .url
