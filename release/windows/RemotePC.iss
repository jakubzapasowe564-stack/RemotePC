#ifndef MyVersion
  #define MyVersion "2.1.2"
#endif
[Setup]
AppId=RemotePC.Windows
AppName=RemotePC
AppVersion={#MyVersion}
AppPublisher=RemotePC
DefaultDirName={localappdata}\Programs\RemotePC
DefaultGroupName=RemotePC
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\..\dist
OutputBaseFilename=RemotePC
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\remotepc-windows.exe
CloseApplications=yes
RestartApplications=no
DisableProgramGroupPage=yes

[Files]
Source: "..\..\windows\desktop\target\release\remotepc-windows.exe"; DestDir: "{app}"; Flags: ignoreversion

[Tasks]
Name: "desktopicon"; Description: "Utwórz skrót na pulpicie"; Flags: unchecked

[Icons]
Name: "{autoprograms}\RemotePC"; Filename: "{app}\remotepc-windows.exe"
Name: "{autodesktop}\RemotePC"; Filename: "{app}\remotepc-windows.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\remotepc-windows.exe"; Description: "Uruchom RemotePC"; Flags: nowait postinstall skipifsilent
