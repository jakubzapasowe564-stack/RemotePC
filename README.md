# RemotePC

RemotePC pozwala sterować komputerem z telefonu. Na Androidzie masz gładzik, klawiaturę, schowek i pliki. Możesz też dodać serwer Linux, żeby sprawdzić jego obciążenie, usługi i katalogi albo otworzyć sesję SSH.

Aplikacja wymaga Androida 8 lub nowszego. Program na PC jest przeznaczony dla Fedory z KDE na Waylandzie. Agent serwera działa na Linuksie z systemd i może działać na tej samej maszynie co program na PC. Telefon łączy się bezpośrednio z urządzeniami przez lokalną sieć IPv4 albo VPN, np. Tailscale.

## Pobieranie i instalacja

| Urządzenie | Plik |
| --- | --- |
| Telefon z Androidem | `RemotePC-<wersja>.apk` |
| Komputer lub serwer Linux | `RemotePC-Linux-<wersja>.zip` |
| Linux, instalacja z terminala | `remotepc-install.sh` |

Paczki i listę zmian dla każdej wersji znajdziesz po zalogowaniu na konto GitHub z dostępem do repozytorium. [Przejdź do Releases](https://github.com/jakubzapasowe564-stack/RemotePC/releases)

### Komputer z Fedorą

1. Rozpakuj paczkę Linux i uruchom `bash RemotePC-Linux/install.sh` ze swojego konta w sesji KDE. RemotePC pojawi się w menu aplikacji i będzie startował po zalogowaniu.
2. W oknie RemotePC kliknij **Włącz mysz i klawiaturę** i zaakceptuj prośbę KDE o dostęp. Jeśli telefon nie widzi komputera, opcja **Udostępnij port w sieci lokalnej** pozwala otworzyć w zaporze port 47441 TCP i UDP dla Twojej podsieci.
3. Na telefonie wybierz **Sparuj komputer** i wpisz 16 znaków z okna PC. Kod działa przez 10 minut i wygasa po sparowaniu. Jeśli wykrywanie nie działa, wpisz też adres IPv4 komputera.

Telefon zapamięta komputer i spróbuje się połączyć przy następnym otwarciu aplikacji. Zamknięcie okna chowa RemotePC do zasobnika KDE. Opcja **Zakończ RemotePC** zatrzymuje połączenia.

Na ekranie parowania wybierz **Pomiń**, jeśli chcesz najpierw obejrzeć aplikację w trybie demo.

### Serwer Linux

Rozpakuj tę samą paczkę i na zwykłym koncie z działającą sesją systemd użytkownika uruchom:

```bash
bash RemotePC-Linux/install-server.sh
~/.local/bin/remotepc-server pair
```

W aplikacji wybierz **Urządzenia → Dodaj urządzenie → Serwer Linux** i przepisz kod z terminala. Jeśli łączysz się przez VPN albo wykrywanie nie działa, wpisz adres IPv4 serwera. Domyślny port to 47442 TCP i UDP. Przy innym porcie wpisz `IPv4:port`.

Serwer udostępnia pliki z `~/RemotePC-Server`. Folder, adres nasłuchu, port i dostępne usługi ustawisz w `~/.config/remotepc-server.json`. Po zmianie ustawień uruchom `systemctl --user restart remotepc-server`. Jeśli usługa ma działać po wylogowaniu, włącz linger dla konta agenta.

### Instalacja Linuksa przez GitHub CLI

Po zalogowaniu przez `gh auth login --web` możesz pobrać i uruchomić instalator z terminala. Potrzebujesz też Pythona 3. Dla komputera wybierz `desktop`, dla serwera `server`.

```bash
(
  set -e
  pobrane=$(mktemp -d)
  trap 'rm -rf -- "$pobrane"' EXIT
  gh release download --repo jakubzapasowe564-stack/RemotePC \
    --dir "$pobrane" --pattern remotepc-install.sh
  bash "$pobrane/remotepc-install.sh" desktop
)
```

## Codzienne używanie

- **Sterowanie PC.** Gładzik obsługuje ruch kursora i przyciski myszy. **Wklej na PC** wysyła tekst do aktywnego okna. Możesz też uruchamiać aplikacje KDE z katalogu, przeglądać procesy użytkownika oraz uśpić, zrestartować lub wyłączyć komputer, jeśli pozwalają na to uprawnienia sesji.
- **Schowek.** W zakładce **Schowek** włącz synchronizację albo **Odbieraj z PC w tle**, żeby odbierać tekst przy włączonym ekranie. Po skopiowaniu tekstu w innej aplikacji użyj kafelka **Wyślij schowek na PC** w szybkich ustawieniach Androida. Limit to 48 kB. Aplikacja pomija tekst oznaczony jako poufny.
- **Pliki.** Przesyłaj pliki w obu kierunkach, do 5 GB na plik. W oknie PC wybierzesz osobno folder odbioru i folder udostępniany telefonowi. Na telefonie miejsce zapisu ustawisz w **Pliki → Folder odbioru na telefonie**. Przerwany transfer trzeba rozpocząć ponownie. Nośniki FAT32 ograniczają pojedynczy plik do niecałych 4 GiB.
- **Sprzęt.** Dotknij nazwy urządzenia, żeby zobaczyć procesor, GPU, RAM, dysk i system. Zakładki **Ogólne** i **Dokładne modele** pokazują odpowiednio skrócone nazwy i szczegóły odczytane z systemu. Na PC przycisk **Odczytaj modele pamięci RAM** pobiera informacje udostępniane przez BIOS.
- **Wake-on-LAN.** Funkcja **Włącz komputer** korzysta z danych karty Ethernet zapisanych przy połączeniu. Włącz Wake-on-LAN w BIOS/UEFI i użyj **Skonfiguruj Wake-on-LAN** w oknie Fedory. Obsługa wybudzania po pełnym wyłączeniu zależy od sprzętu.
- **Serwer.** Aplikacja pokazuje obciążenie, pamięć, dysk, listę usług systemd i podfoldery systemowe w trybie odczytu. **Połącz przez SSH** otwiera klienta SSH na telefonie. Na serwerze musi działać usługa SSH.

W konfiguracji serwera pole `services` pozwala wskazać usługi, których logi mają być dostępne w aplikacji. Taki wpis dodaje usługę użytkownika i pozwala nią sterować w granicach uprawnień konta agenta:

```json
{"unit": "backup.service", "scope": "user", "control": true}
```

Dla usługi systemowej użyj `"scope": "system"`. Domyślny port SSH to 22. Możesz zmienić podpowiadany port przez `ssh_port`.

## Aktualizacje

- **Android.** Zainstaluj APK z Releases jako aktualizację aplikacji. Jeśli chcesz sprawdzać wersje z telefonu, przejdź do **Urządzenia → Aktualizacje GitHub** i podaj token ograniczony do tego repozytorium z uprawnieniem **Contents: Read-only**. Aplikacja sprawdza podpis i sumę SHA-256 pobranego APK.
- **Linux.** Użyj `~/.local/bin/remotepc-update desktop` lub `~/.local/bin/remotepc-update server`. Instalator weryfikuje wersję, rozmiar i sumę kontrolną paczki oraz zachowuje konfigurację i parowanie.

Przy przejściu z wydania 1.8.2 lub starszego na wersję z binarkami Rust pobierz raz aktualny `remotepc-install.sh` z Releases, zgodnie z instrukcją instalacji z terminala powyżej. Ten instalator obsługuje nowy format paczki.

## Zarządzanie dostępem

Każdy komputer lub serwer przyjmuje jedno parowanie z telefonem. Kod służy do pierwszego połączenia, a kolejne połączenia używają zapamiętanego certyfikatu TLS i tokenu. Dostęp odbierzesz przyciskiem **Odłącz zapamiętany telefon** w oknie PC lub poleceniem `~/.local/bin/remotepc-server revoke` na serwerze. W Androidzie możesz usunąć zapamiętane urządzenie z listy.

Informacje o kodzie, budowaniu i przygotowaniu paczek są w dokumentacji projektu. [Budowanie i wydawanie](https://github.com/jakubzapasowe564-stack/RemotePC/blob/main/release/README.md)
