#ifndef MyVersion
  #define MyVersion "2.2.0"
#endif
[Setup]
AppId=RemotePC.Windows
AppName=RemotePC
AppVersion={#MyVersion}
AppPublisher=RemotePC
AppPublisherURL=https://github.com/jakubzapasowe564-stack/RemotePC
DefaultDirName={localappdata}\Programs\RemotePC
DefaultGroupName=RemotePC
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\..\dist
OutputBaseFilename=RemotePC
SetupIconFile=RemotePC.ico
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\remotepc-windows.exe
CloseApplications=yes
RestartApplications=no
DisableProgramGroupPage=yes
VersionInfoVersion={#MyVersion}.0
VersionInfoDescription=RemotePC Windows Installer
VersionInfoProductName=RemotePC

[Languages]
Name: "polish"; MessagesFile: "compiler:Languages\Polish.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Files]
Source: "..\..\windows\desktop\target\release\remotepc-windows.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "RemotePC.ico"; DestDir: "{app}"; Flags: ignoreversion

[Tasks]
Name: "desktopicon"; Description: "Utwórz skrót na pulpicie"; Flags: unchecked
Name: "autostart"; Description: "Uruchamiaj RemotePC w tle po zalogowaniu"; Flags: unchecked

[Icons]
Name: "{autoprograms}\RemotePC"; Filename: "{app}\remotepc-windows.exe"; IconFilename: "{app}\RemotePC.ico"
Name: "{autodesktop}\RemotePC"; Filename: "{app}\remotepc-windows.exe"; IconFilename: "{app}\RemotePC.ico"; Tasks: desktopicon
Name: "{userstartup}\RemotePC"; Filename: "{app}\remotepc-windows.exe"; Parameters: "--autostart"; IconFilename: "{app}\RemotePC.ico"; Tasks: autostart

[Run]
Filename: "{app}\remotepc-windows.exe"; Description: "Uruchom RemotePC"; Flags: nowait postinstall skipifsilent
