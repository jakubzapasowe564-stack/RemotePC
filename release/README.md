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

Wersję ustaw w `app/build.gradle`, `release/version.txt` i widoku urządzeń Androida. Opis zmian przygotuj w `release/notes/vX.Y.Z.md`.

GitHub Actions buduje APK do podpisania, testuje i buduje AppImage, po czym tworzy szkic wydania. Aby Android mógł zaktualizować poprzednią wersję, APK musi zostać podpisany tym samym kluczem. Po podpisaniu:

```bash
python3 release/package.py RemotePC-X.Y.Z.apk RemotePC-X.Y.Z-x86_64.AppImage dist
```

Publikuj razem podpisany APK, AppImage i `remotepc-release.json`. Manifest zawiera wersje, rozmiary i SHA-256. Nie publikuj niepodpisanego APK. Każde wydanie ma osobny opis zmian.

Od 2.1.1 publiczny kanał `RemotePC-Releases` zawiera wyłącznie pliki instalacyjne, manifest i opisy wydań. Źródła pozostają w prywatnym repozytorium RemotePC. Skrypt `release/publish-2.1.1.sh` podpisuje APK lokalnie, publikuje oba pliki i sprawdza anonimowe pobieranie z publicznego kanału. Przy kolejnych wydaniach publikuj te same zweryfikowane pliki również w tym kanale.
