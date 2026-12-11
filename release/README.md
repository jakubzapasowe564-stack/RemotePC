# Budowanie i wydawanie RemotePC

Kod aplikacji Android jest w Kotlinie. WebView wyświetla zasoby HTML, CSS i JavaScript z katalogu `app/src/main/assets`. Program na PC i agent serwera są w Ruście. Oba korzystają z kodu protokołu w `linux/wire` i obsługi połączeń w `linux/host`.

## Android

Otwórz główny katalog repozytorium w Android Studio z Android SDK 35. Do budowania z terminala potrzebujesz JDK 17 i Gradle 8.9.

```bash
gradle :app:testDebugUnitTest :app:assembleDebug
```

## Linux

Do budowania potrzebny jest Rust, `pkg-config` i nagłówki OpenSSL. Okno programu na PC korzysta również z nagłówków Fontconfig. Na Fedorze pakiety deweloperskie nazywają się `openssl-devel` i `fontconfig-devel`, a na Debianie `libssl-dev` i `libfontconfig-dev`.

```bash
cargo build --locked --manifest-path linux/desktop/Cargo.toml
cargo build --locked --manifest-path linux/host/Cargo.toml
cargo test --locked --manifest-path linux/wire/Cargo.toml
```

Z repozytorium można też uruchomić `bash desktop/install.sh` albo `bash desktop/install-server.sh`. Oba instalatory budują program, gdy korzystasz ze źródeł. W paczce z Releases instalują gotowe pliki wykonywalne. Konfiguracja, parowania i klucze TLS pozostają w dotychczasowych katalogach stanu.

Test zgodności uruchamia poprzedni agent serwera z tagu `v1.8.2`, a potem nowy z tym samym certyfikatem i zapisanym parowaniem. Sprawdza też wykrywanie, przesyłanie plików oraz odpowiedzi usług serwera.

## Paczka wydania

Numer wersji znajduje się w `app/build.gradle` i w widoku urządzeń w `app/src/main/assets/live.js`. Opis zmian dla danego wydania jest w pliku `release/notes/vX.Y.Z.md`. GitHub Actions kopiuje go do odpowiedniego wydania w Releases.

Po zmianie wersji GitHub Actions buduje APK do podpisania i otwiera szkic wydania. APK przeznaczony do aktualizacji musi mieć ten sam podpis co poprzednia wersja. Po podpisaniu pliku utworzysz paczkę Linux i manifest poleceniem:

```bash
python3 release/package.py RemotePC-X.Y.Z.apk katalog-wynikowy
```

Komplet wydania obejmuje podpisany APK, ZIP dla Linuksa, `remotepc-install.sh` oraz `remotepc-release.json`. Po publikacji GitHub Actions sprawdza rozmiary i sumy kontrolne paczek oraz zostawia pięć najnowszych stabilnych wydań.
