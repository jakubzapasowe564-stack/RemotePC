# RemotePC

Telefon z Androidem jako gładzik, klawiatura i menedżer plików dla komputera z Windows lub Linuksem. Urządzenia łączą się przez lokalną sieć IPv4 lub prywatny VPN, np. Tailscale.

**[Pobierz RemotePC na Windows](https://github.com/jakubzapasowe564-stack/RemotePC/releases/download/windows-v2.2.0/RemotePC.exe)** · **[Android i Linux](https://github.com/jakubzapasowe564-stack/RemotePC/releases/latest)**

| Urządzenie | Wymagania | Plik z wydania |
| --- | --- | --- |
| Telefon | Android 8 lub nowszy | `RemotePC-<wersja>.apk` |
| Komputer | Windows 10/11 x64 | `RemotePC.exe` |
| Komputer | Linux x86_64, środowisko docelowe Fedora KDE z Waylandem | `RemotePC-<wersja>-x86_64.AppImage` |

## Pierwsze połączenie

1. **Windows:** uruchom pobrany instalator `RemotePC.exe`. **Linux:** nadaj AppImage uprawnienie do wykonywania i otwórz plik. Aplikacja instaluje się na koncie użytkownika.
2. **Na telefonie** zainstaluj APK, otwórz parowanie i wpisz 16-znakowy kod z okna RemotePC na komputerze. Kod działa przez 10 minut lub do pierwszego użycia.
3. **Aby sterować kursorem**, na PC wybierz **Włącz mysz i klawiaturę** (w KDE zaakceptuj też prośbę o dostęp).

Jeśli telefon nie wykrywa PC, wpisz ręcznie jego adres IPv4. Zezwól na port 47441 (TCP i UDP) wyłącznie w zaufanej sieci prywatnej. Po zamknięciu okna RemotePC nadal działa w zasobniku. Tam możesz zakończyć program.

## Co możesz zrobić z telefonu

- Przesuwać kursor, klikać i wklejać tekst do aktywnego okna.
- Wysyłać i odbierać pliki do 5 GB oraz synchronizować schowek. Kafelek **Wyślij schowek na PC** działa także z innych aplikacji.
- Przeglądać procesy i ich zużycie CPU oraz RAM, uruchamiać aplikacje i sprawdzać modele podzespołów.
- Wybudzić komputer przez Wake-on-LAN, jeśli sprzęt i sieć obsługują tę funkcję.

## Aktualizacje

Wybierz **Sprawdź aktualizację** w aplikacji na urządzeniu, które chcesz zaktualizować. Od 2.1.1 pakiety są pobierane z publicznych wydań GitHuba bez konta i tokenu. PC sprawdza sumę pakietu. Windows pobiera własne wydania i prosi o potwierdzenie uruchomienia instalatora. Na Androidzie potwierdź instalację podpisanego APK. Parowanie jest zachowywane.

<details>
<summary>Fedora, uruchamianie bez FUSE i przejście z wersji 2.1.0</summary>

Jeśli brakuje narzędzi do obsługi schowka, okien dialogowych lub odczytu sprzętu, na Fedorze zainstaluj zależności:

```bash
sudo dnf install kdialog wl-clipboard gtk3 curl pciutils dmidecode fontconfig libxkbcommon
```

Jeśli AppImage nie uruchamia się z powodu braku FUSE, uruchom pobrany plik z opcją `--appimage-extract-and-run`.

Przy przejściu z 2.1.0 pobierz oba nowe pakiety ręcznie. Na PC zakończ RemotePC z zasobnika i uruchom pobrany AppImage z opcją `--replace-installed`. Możesz połączyć ją z opcją uruchamiania bez FUSE.

</details>

## Projekt

Android korzysta z Kotlina i lokalnego interfejsu WebView. Aplikacje Windows i Linux są napisane w Ruście i korzystają ze wspólnego transportu TLS. Każde wydanie ma własny, krótki opis zmian.

[Budowanie i wydawanie Android/Linux](release/README.md) · [Windows](release/windows/README.md) · [Historia wydań](https://github.com/jakubzapasowe564-stack/RemotePC/releases)
