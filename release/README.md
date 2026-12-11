# Budowanie i wydawanie RemotePC

W wydaniu 1.8.2 aplikacja Android korzysta z Kotlina i Javy, a program na PC i agent serwera działają w Pythonie. Moduł w `linux/wire` zawiera implementację formatu wiadomości i transferu w Ruście.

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

## Agent serwera w Ruście

Kod bezgłowego agenta jest w `linux/host`. W gałęzi migracji można zainstalować go na koncie istniejącego serwera poleceniem `bash linux/host/install-server.sh`. Do budowania potrzebny jest Rust, `pkg-config` i pakiet nagłówków OpenSSL (`libssl-dev` na Debianie, `openssl-devel` na Fedorze). Usługa używa dotychczasowego pliku konfiguracji i katalogu stanu.

Test zgodności uruchamia kolejno agenta w Pythonie i w Ruście z tym samym certyfikatem oraz zapisanym parowaniem. Po zbudowaniu agenta można go uruchomić przez `python3 linux/host/tests/compatibility.py linux/host/target/debug/remotepc-server`.

## Kod aplikacji Android w gałęzi migracji

Kod aplikacji Android jest w Kotlinie. Interfejs WebView nadal korzysta z zasobów HTML, CSS i JavaScript z katalogu `app/src/main/assets`. Test `ControlsTest` sprawdza metody udostępniane temu interfejsowi.
