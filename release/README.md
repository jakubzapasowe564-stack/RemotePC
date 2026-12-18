# Budowanie i wydawanie RemotePC

Android korzysta z Kotlina i lokalnych zasobów WebView. PC to Rust, a `linux/host` i `linux/wire` zawierają współdzieloną obsługę protokołu.

## Kompilacja

```bash
gradle :app:testDebugUnitTest :app:assembleDebug
cargo test --locked --manifest-path linux/wire/Cargo.toml
cargo test --locked --manifest-path linux/desktop/Cargo.toml
```

Android wymaga SDK 35, JDK 17 i Gradle 8.9. Rust wymaga nagłówków OpenSSL, Fontconfig, Wayland i libxkbcommon. Do przygotowania jednoplikowego pakietu Linux potrzebny jest AppImageTool:

```bash
python3 release/package.py --linux-only dist
```

## Wydanie

Wersję ustaw w `app/build.gradle`, `release/version.txt` i `windows/version.txt`. Opis zmian przygotuj w `release/notes/vX.Y.Z.md`.

GitHub Actions buduje APK do podpisania, testuje i buduje AppImage, po czym tworzy szkic wydania. Aby Android mógł zaktualizować poprzednią wersję, APK musi zostać podpisany tym samym kluczem. Po podpisaniu:

```bash
python3 release/package.py RemotePC-X.Y.Z.apk RemotePC-X.Y.Z-x86_64.AppImage dist
```

Publikuj razem podpisany APK, AppImage, `RemotePC.exe`, `remotepc-release.json` i `remotepc-windows.json`. Wyjątek 2.2.0 dodaje wyłącznie port Windows, a nie nowe APK i AppImage. Manifest zawiera wersje, rozmiary i SHA-256. Nie publikuj niepodpisanego APK. Każde wydanie ma osobny opis zmian.

Od 2.1.1 aplikacje pobierają aktualizacje bez tokenu z publicznych wydań RemotePC. Skrypt `release/publish.sh` podpisuje APK lokalnie, publikuje gotowe pakiety i sprawdza anonimowe pobieranie z GitHub Releases.
