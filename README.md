# RemotePC 1.8.1

RemotePC łączy telefon z Androidem 8 lub nowszym i komputer z Fedorą KDE w sesji Wayland. Oba urządzenia powinny mieć dostęp do tej samej lokalnej sieci IPv4. Prywatne GitHub Releases dostarcza aktualizacje Androida i Linuksa. Polecenia sterowania i transfery przechodzą bezpośrednio między telefonem a komputerem.

## Jednorazowe uruchomienie

1. Rozpakuj RemotePC-Linux-1.8.1.zip. Z terminala wykonaj `bash RemotePC-Linux/install.sh` w katalogu zawierającym rozpakowany folder, ze swojego konta w sesji KDE. Instalator dodaje program do menu i autostartu przy logowaniu. Użycie administratora jest potrzebne wyłącznie do instalacji brakujących pakietów lub zmiany zapory.
2. W oknie RemotePC wybierz **Włącz mysz i klawiaturę** i zaakceptuj systemowe uprawnienia. Jeżeli KDE zaoferuje zapamiętanie zgody, zaznacz tę opcję. Możliwość przywracania zgody zależy od wersji i konfiguracji portalu KDE.
3. Jeżeli firewalld filtruje połączenia, wybierz **Udostępnij port w sieci lokalnej**. Program pokazuje podsieć i prosi o zgodę na port 47441 TCP i UDP.
4. Na telefonie otwórz **Sparuj komputer** i wpisz 16 znaków widocznych na PC. Spacje nie mają znaczenia. Kod jest aktywny przez 10 minut i wygasa przy pierwszym parowaniu. Po zmianie adresu IP telefon ponownie wyszukuje zapamiętany certyfikat. Jeżeli Wi-Fi blokuje rozgłoszenia, rozwiń pole adresu IP i podaj adres z okna PC podczas parowania. Sieci gościnne z izolacją klientów mogą blokować także bezpośrednie połączenia.
5. Przy następnych uruchomieniach telefon łączy się automatycznie, kiedy komputer działa, użytkownik jest zalogowany i urządzenia widzą się w sieci. Zamknięcie okna PC chowa je do zasobnika KDE. **Zakończ RemotePC** zatrzymuje serwer.

## Serwer Linux oraz kilka urządzeń

Na Androidzie wybierz **Urządzenia → Dodaj urządzenie → Serwer Linux**. Sparowane PC i serwery zostają na liście po ponownym uruchomieniu telefonu. Widok serwera pokazuje zasoby, usługi oraz katalogi systemowe w trybie odczytu. Kafelek schowka korzysta z ostatnio wybranego PC.

1. Na serwerze rozpakuj `RemotePC-Linux-1.8.1.zip` i wykonaj `bash RemotePC-Linux/install-server.sh` jako zwykły użytkownik z działającą sesją systemd użytkownika. Do uruchomienia bez instalatora użyj `python3 RemotePC-Linux/server_agent.py run`.
2. W drugim terminalu wykonaj `~/.local/bin/remotepc-server pair` lub odpowiednio `python3 RemotePC-Linux/server_agent.py pair` i wpisz kod w aplikacji. Gdy urządzenia są w różnych podsieciach tego samego VPN, dodaj ręcznie adres serwera. Domyślny port serwera to **47442 TCP/UDP**. PC ma osobny port **47441**, więc oba tryby mogą działać na tym samym Linuksie. W przypadku innego portu wpisz `IPv4:port`.
3. Domyślnie udostępniony jest folder `~/RemotePC-Server`. W `~/.config/remotepc-server.json` możesz zmienić folder, adres nasłuchu i port oraz dodać usługi. Przy używaniu VPN jako adres nasłuchu możesz podać lokalny IPv4 interfejsu VPN. Po zmianie konfiguracji uruchom `systemctl --user restart remotepc-server`.

Zakładka **Usługi** pokazuje jednostki załadowane w systemd, w tym aktywne, nieaktywne i uszkodzone. Wpisy w tablicy `services` dodają konkretne jednostki oraz umożliwiają odczyt ich dziennika.

**Połącz przez SSH** otwiera aplikację Androida obsługującą adres `ssh://`. Nazwę konta i port można zmienić przed otwarciem. Połączenie trafia do adresu zapamiętanego w parowaniu, również przez Tailscale. Serwer musi mieć uruchomiony własny serwer SSH. Domyślny port to 22, a opcja `ssh_port` zmienia podpowiedź w RemotePC.

**Foldery systemowe** pokazują podkatalogi dostępne dla konta agenta w typowych katalogach, takich jak `/etc`, `/usr`, `/var` i `/home`. Widok pomija ukryte katalogi oraz dowiązania symboliczne.

Przykładowy wpis w tablicy `services`

```json
{"unit":"backup.service","scope":"user","control":true}
```

Ustaw `scope` na `system` dla usług systemowych. Pole `control` udostępnia Start, Stop i Restart w ramach istniejących uprawnień użytkownika agenta. Agent odczytuje tylko skonfigurowane usługi i te logi, do których to konto ma dostęp. Jeśli agent ma pozostać uruchomiony po wylogowaniu, włącz linger dla konta zgodnie z konfiguracją systemd na serwerze.

## Schowek i specyfikacja

- **Schowek → Odbieraj z PC w tle** uruchamia usługę z powiadomieniem. Gdy ekran jest włączony, nowe kopie z PC trafiają do schowka telefonu także w innych aplikacjach. Pierwsze sprawdzenie zapamiętuje stan schowka PC. Usługę można wyłączyć w aplikacji lub z powiadomienia.
- **Telefon → PC poza RemotePC** działa po dotknięciu kafelka **Wyślij schowek na PC** w szybkich ustawieniach Androida. Dodaj go raz w zakładce **Schowek → Dodaj kafelek**. Ta sama akcja jest w powiadomieniu, jeśli włączysz odbiór w tle. Dla zaznaczonego tekstu można też użyć menu zaznaczenia lub udostępniania. Android udostępnia schowek po uzyskaniu fokusu przez krótkie okno wysyłania. Tekst oznaczony jako poufny jest pomijany.
- Dotknij nazwy komputera. Obie zakładki pokazują procesor, kartę graficzną, RAM, dysk i system. **Ogólne** pokazuje krótsze nazwy CPU i GPU oraz typową pojemność RAM, np. 16 GB. **Dokładne modele** pokazują pełne nazwy CPU, producenta i model karty, VRAM, jeśli jest dostępny, oraz dokładną pamięć widoczną dla systemu. Jeżeli producent nie udostępnia nazwy handlowej, aplikacja pokazuje identyfikator podsystemu PCI. Numery części modułów RAM można odczytać w oknie Fedory przyciskiem **Odczytaj modele pamięci RAM**, jeśli BIOS je udostępnia.

## Transfery, foldery i połączenie

- Transfer do 5 GB (5 000 000 000 bajtów) na plik w obu kierunkach. Pamięć pozostaje ograniczona do małych buforów. Buforowany osobno plik tymczasowy jest zapisywany w folderze odbioru na PC i zastępowany docelową nazwą po pełnym zapisie. Na telefonie dane trafiają bezpośrednio do wybranej lokalizacji. Obowiązuje wolne miejsce i limit systemu plików, np. FAT32 ogranicza pojedynczy plik do niecałych 4 GiB. Przerwane transfery trzeba ponowić.
- W oknie Fedory ustaw oddzielnie odbiór z telefonu i folder z plikami dostępnymi do pobierania na telefonie. W Androidzie **Pliki → Folder odbioru na telefonie** pozwala zapamiętać albo wyczyścić folder.
- Menedżer zadań pokazuje procesy zalogowanego użytkownika, PID, CPU i RAM. Dane odświeżają się co 3,5 s przy otwartej karcie. Udostępnia wyszukiwanie i sortowanie oraz uruchamianie programów z katalogu systemowego. Procesy chronione pozostają zablokowane. CPU oznacza procent jednego rdzenia, więc wynik ponad 100% jest możliwy.
- Automatyczny schowek działa w obu kierunkach po włączeniu przełącznika. Po powrocie do zapamiętanej sesji RemotePC odczytuje zmiany skopiowane podczas korzystania z innych aplikacji. Android wymaga aktywnego okna do odczytu schowka. Klipy oznaczone jako poufne pomija przy odczycie.
- Wake-on-LAN wymaga Ethernetu, włączenia funkcji w BIOS/UEFI i konfiguracji profilu Ethernet w oknie Fedory. Po zapisaniu ustawienia połącz ponownie Ethernet lub uruchom komputer ponownie, otwórz RemotePC i poczekaj na połączenie telefonu. Telefon zapamięta dane karty. Po uśpieniu lub wyłączeniu użyj **Włącz komputer**. Obsługa startu ze stanu wyłączenia zależy od sprzętu i zasilania karty. Aplikacja pokazuje aktualny status, niezależnie od wysłania pakietu.

## Testy na urządzeniach

- Przesuń palcem po gładziku. W dużym widoku masz oba przyciski myszy. W sekcji klawiatury **Wklej na PC** umieszcza tekst w schowku komputera i wysyła Ctrl+V do aktywnego okna.
- W modułach aplikacji otwórz Kalkulator i zamknij go po potwierdzeniu. Katalog obsługuje zainstalowane programy Dolphin, KCalc, KWrite, Kate, Okular i Ustawienia systemu, uruchomione przez zalogowanego użytkownika.
- Wyślij plik w obu kierunkach i sprawdź skonfigurowane foldery. Domyślną lokalizacją na PC jest podfolder RemotePC katalogu pobierania. W Androidzie możesz wybrać folder odbioru albo wskazać miejsce zapisu osobno. Istniejące pliki na PC otrzymują numerowaną kopię.
- Włącz **Synchronizacja** w zakładce Schowek. Kiedy RemotePC jest widoczne na telefonie, aplikacja obserwuje zmiany tekstu i okresowo sprawdza jego stan na PC. Są też ręczne przyciski kopiowania. Limit tekstu wynosi 48 kB.
- Wyłączanie, uśpienie i restart proszą o potwierdzenie na telefonie. Wykonanie wymaga uprawnień użytkownika sesji do danej operacji w Fedorze.
- Opcja **Pomiń** wciąż otwiera demonstrację. Przycisk **Sparuj komputer** na jej pulpicie uruchamia właściwe parowanie.

## Zarządzanie dostępem

Kod uwierzytelnia odpowiedź komputera na losowe wyzwanie podczas wykrywania. Telefon przypina certyfikat TLS, tworzy losowy 256-bitowy token i przechowuje go w prywatnych danych aplikacji. PC zapisuje skrót tokenu i akceptuje jeden sparowany telefon. Wygenerowanie nowego kodu pozwala wymienić telefon przy udanym parowaniu. **Odłącz zapamiętany telefon** w oknie PC odbiera dostęp. **Zapomnij komputer** usuwa lokalne dane z telefonu. Dane stacji i klucz TLS znajdują się w katalogu stanu użytkownika pod `remotepc`. Do budowania instalatora służy `desktop/package-host.py`.

## Budowanie

Otwórz katalog RemotePC w Android Studio z Android SDK 35. Projekt używa Android Gradle Plugin 8.7.3, zgodnego Gradle 8.9 i JDK 17. Możesz również uruchomić `gradle :app:assembleDebug` przy użyciu lokalnej instalacji Gradle 8.9.

Do wydania użyj opcji **Generate Signed Bundle / APK → APK → release** i klucza wydania RemotePC. APK podpisano kluczem o aliasie `remotepc`. Prywatne pliki klucza znajdują się w katalogu `signing/` obok katalogu projektu w oryginalnym obszarze roboczym. Zachowaj jego prywatną kopię. W archiwum źródeł są tylko pliki projektu.

## Instalacja i aktualizacja z prywatnego GitHuba

Na Linuksie potrzebny jest GitHub CLI (`gh`) z dostępem do repozytorium i Python 3. Zaloguj się przez `gh auth login --web`, a potem uruchom:

```bash
(
  set -e
  local_tmp=$(mktemp -d)
  trap 'rm -rf -- "$local_tmp"' EXIT
  gh release download --repo jakubzapasowe564-stack/RemotePC --dir "$local_tmp" --pattern 'remotepc-install.sh'
  bash "$local_tmp/remotepc-install.sh" server
)
```

Dla Fedory z KDE użyj `desktop` zamiast `server`. Późniejsze wydania instalujesz poleceniem `~/.local/bin/remotepc-update server` lub `~/.local/bin/remotepc-update desktop`. Instalator porównuje wersję, rozmiar i SHA-256 pakietu, a następnie zachowuje dotychczasowe parowania i konfigurację.

Na Androidzie pobierz raz podpisany APK z prywatnego wydania i zainstaluj go na dotychczasowej aplikacji. W RemotePC otwórz **Urządzenia → Aktualizacje GitHub** i ustaw własny fine-grained token ograniczony do tego repozytorium z uprawnieniem **Contents: Read-only**. Twój token jest szyfrowany kluczem Android Keystore. Aktualizator sprawdza numer wersji, SHA-256, rozmiar, identyfikator pakietu i zgodność podpisu.

## Wydawanie aktualizacji

1. Zwiększ `versionCode` i zmień `versionName` w `app/build.gradle` oraz wersję w widoku urządzeń.
2. Zbuduj APK z dotychczasowym kluczem podpisu. Polecenie `python3 release/package.py ŚCIEŻKA_DO_APK KATALOG_WYNIKOWY` tworzy ZIP Linux, instalator i manifest z numerami wersji, nazwami, rozmiarami i SHA-256 pakietów.
3. Do szkicu wydania o tagu `vMAJOR.MINOR.PATCH` dołącz APK, ZIP, manifest i `remotepc-install.sh`. Po weryfikacji opublikuj wydanie jako najnowsze.
4. GitHub Actions sprawdza pliki najnowszego wydania i zachowuje pięć najnowszych stabilnych wydań, usuwając starsze wraz z ich tagami. Szkice i wydania wstępne są pomijane.
