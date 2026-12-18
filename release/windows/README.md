# RemotePC dla Windows (x64)

Windows 10/11, aplikacja Rust, instalacja bez uprawnień administratora. Instalator `RemotePC.exe` instaluje aplikację i skrót oraz umożliwia odinstalowanie z ustawień Windows.

Na Windows z Rust MSVC, narzędziami kompilacji Visual Studio, Perl i NASM (vendored OpenSSL) oraz Inno Setup 6:

```powershell
cargo test --manifest-path windows/desktop/Cargo.toml
cargo build --release --manifest-path windows/desktop/Cargo.toml
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" release/windows/RemotePC.iss
```

Wynik: `dist/RemotePC.exe`. W systemie Windows zezwól RemotePC na dostęp tylko w sieci prywatnej, otwórz aplikację i sparuj telefon kodem. Android korzysta z istniejącego protokołu RPC2 i portu TCP/UDP 47441. Stan konta Windows w LocalAppData pozostaje przy aktualizacji instalatora.

Pierwsza wersja portu: okno musi pozostać otwarte. Brak automatycznej aktualizacji, zasobnika, WOL, uśpienia, dokładnego GPU/RAM i wyboru folderów. Zakończenie procesów ograniczone do programów w profilu użytkownika. Sterowanie wejściem i zasilaniem wymagają włączenia na komputerze. Instalator nie jest podpisany Authenticode.
