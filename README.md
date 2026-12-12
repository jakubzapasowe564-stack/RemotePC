# RemotePC

RemotePC pozwala sterować komputerem z telefonu przez lokalną sieć IPv4 lub prywatny VPN, np. Tailscale. Aplikacja na Androida działa od Androida 8. Program na PC jest przeznaczony dla Linuksa x86_64, w szczególności Fedory KDE na Waylandzie.

## Pobieranie

[**Pobierz najnowszą wersję**](https://github.com/jakubzapasowe564-stack/RemotePC/releases/latest)

| Urządzenie | Plik |
| --- | --- |
| Android | `RemotePC-<wersja>.apk` |
| Linux x86_64 | `RemotePC-<wersja>-x86_64.AppImage` |

Repozytorium jest prywatne — pobieranie wymaga dostępu do GitHub.

## Instalacja

**Linux:** pobierz AppImage, w menedżerze plików nadaj mu uprawnienie do wykonywania i uruchom. Program instaluje się w katalogu użytkownika, dodaje pozycję w menu i autostart KDE. Nie trzeba rozpakowywać archiwum. Jeśli system nie pozwala uruchomić AppImage z FUSE, w katalogu pobierania wykonaj:

```bash
chmod +x RemotePC-2.1.0-x86_64.AppImage
./RemotePC-2.1.0-x86_64.AppImage --appimage-extract-and-run
```

Na Fedorze funkcje sterowania i sprzętu korzystają z narzędzi KDE i Linuksa (m.in. kdialog, wl-clipboard, gtk-launch, curl, pciutils, dmidecode). Jeśli ich brakuje: `sudo dnf install kdialog wl-clipboard gtk3 curl pciutils dmidecode fontconfig libxkbcommon`.

**Android:** zainstaluj APK. Na pierwszym uruchomieniu otwórz RemotePC na PC, wybierz na telefonie parowanie i wpisz 16-znakowy kod. Jeśli wykrywanie nie działa, wpisz adres IPv4 komputera. Na PC kliknij **Włącz mysz i klawiaturę** i zaakceptuj prośbę KDE o dostęp. Port PC to 47441 TCP i UDP; można go udostępnić lokalnej podsieci z okna programu.

## Aktualizacje

W obu aplikacjach wybierz **Sprawdź aktualizację**. Na PC pobrany pakiet zostanie zweryfikowany, podmieniony i uruchomiony ponownie. Na telefonie potwierdź systemowe okno instalacji (Android nie pozwala zwykłej aplikacji na cichą instalację APK). Dane i parowanie pozostają na urządzeniu.

Jeśli aktualizacje wymagają dostępu do prywatnego GitHub, ustaw jednorazowo token ograniczony do tego repozytorium (Contents: Read-only). Linux może skorzystać również z istniejącego logowania `gh`. Token nie jest osadzony w pakietach. Wydania od 2.1.0 nie zawierają osobnego serwera Linux.

## Funkcje

- Gładzik, mysz, klawiatura i uruchamianie aplikacji.
- Synchronizacja schowka, także odbieranie przy włączonym ekranie. Kafelek **Wyślij schowek na PC** umożliwia wysyłanie z innych aplikacji.
- Pliki w obu kierunkach (do 5 GB na plik) oraz wybór folderu odbioru.
- Informacje o sprzęcie, procesach i zarządzanie zasilaniem.
- Wake-on-LAN na kompatybilnym sprzęcie.

Po zamknięciu okna PC RemotePC pozostaje w zasobniku KDE. Opcja **Zakończ RemotePC** zatrzymuje połączenia. Kod parowania wygasa po 10 minutach albo po użyciu; kolejne połączenia wykorzystują zapisane dane TLS i token. Dostęp można odebrać przyciskiem **Odłącz zapamiętany telefon**.

## Kod źródłowy

Android: Kotlin. Linux: Rust. [Budowanie i wydawanie](release/README.md) · [Wydania i zmiany](https://github.com/jakubzapasowe564-stack/RemotePC/releases).
