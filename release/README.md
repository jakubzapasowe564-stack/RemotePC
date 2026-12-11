# Budowanie i wydawanie RemotePC

Aplikacja Android korzysta z Kotlina i Javy. Program na PC i agent serwera działają w Pythonie. Moduł w `linux/wire` zawiera implementację formatu wiadomości i transferu w Ruście.

## Android

Otwórz główny katalog repozytorium w Android Studio z Android SDK 35. Do budowania z terminala potrzebujesz JDK 17 i Gradle 8.9.

```bash
gradle :app:testDebugUnitTest :app:assembleDebug
```

Testy modułu Rust uruchomisz poleceniem `cargo test --locked --manifest-path linux/wire/Cargo.toml`.

## Paczka wydania

Numer wersji znajduje się w `app/build.gradle` i w widoku urządzeń w `app/src/main/assets/live.js`. Opis zmian dla danego wydania jest w pliku `release/notes/vX.Y.Z.md`. GitHub Actions kopiuje go do odpowiedniego wydania w Releases.

Po zmianie wersji GitHub Actions buduje APK do podpisania i otwiera szkic wydania. APK przeznaczony do aktualizacji musi mieć ten sam podpis co poprzednia wersja. Po podpisaniu pliku utworzysz paczkę Linux i manifest poleceniem:

```bash
python3 release/package.py RemotePC-X.Y.Z.apk katalog-wynikowy
```

Komplet wydania obejmuje podpisany APK, ZIP dla Linuksa, `remotepc-install.sh` oraz `remotepc-release.json`. Po publikacji GitHub Actions sprawdza rozmiary i sumy kontrolne paczek oraz zostawia pięć najnowszych stabilnych wydań.
