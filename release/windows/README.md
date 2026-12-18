# RemotePC dla Windows (x64)

Windows 10/11, aplikacja Rust, instalacja bez uprawnień administratora. Instalator `RemotePC.exe` instaluje aplikację i skrót oraz umożliwia odinstalowanie z ustawień Windows.

Na Windows z Rust MSVC, narzędziami kompilacji Visual Studio, Pythonem, Perl i NASM oraz Inno Setup 6:

```powershell
cargo test --release --manifest-path windows/desktop/Cargo.toml
cargo build --release --manifest-path windows/desktop/Cargo.toml
python release/windows/icon.py
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" "/DMyVersion=$((Get-Content windows/version.txt).Trim())" release/windows/RemotePC.iss
```

Wynik: `dist/RemotePC.exe`. Na Windows zezwól RemotePC na połączenia w sieci prywatnej, otwórz aplikację i sparuj telefon kodem. Android korzysta z istniejącego TLS/RPC2 i portu TCP/UDP 47441. Stan konta Windows w LocalAppData pozostaje przy aktualizacji instalatora.

Okno można zamknąć do zasobnika, a instalator pozwala włączyć start po zalogowaniu. Zdalne sterowanie wejściem i zasilaniem wymagają włączenia na komputerze. Wake-on-LAN wymaga obsługi sprzętowej i właściwych ustawień adaptera oraz UEFI. Zakończenie procesów ograniczone do procesów bieżącego użytkownika; chronione składniki Windows są wykluczone. Zwykłe zamknięcie wysyła WM_CLOSE; wymuszenie należy potwierdzić na telefonie.

## Wydawanie

Windows ma niezależny tag `windows-vX.Y.Z`, plik `windows/version.txt` i manifest `remotepc-windows.json`. GitHub Actions publikuje instalator z gałęzi main po przejściu testów Windows i współdzielonego transportu Linux. Nie zmienia najnowszego wydania Android/Linux. Instalator nie jest podpisany Authenticode; aktualizacje weryfikują rozmiar, nagłówek PE i SHA-256, a użytkownik potwierdza instalację.
