; PhotoMesa installer (Inno Setup 6). Built by photomesa.ps1, which passes Stage, OutDir and Version.
; Per user, no administrator. portable.txt keeps the settings in {app}\data, apart from an
; installed FilmCraft; that folder is never packaged and an uninstall leaves it in place.
[Setup]
AppId={{B7C6E0B4-6F0E-4C0B-9B0C-2D8B5E6C41A7}
AppName=PhotoMesa
AppVersion={#Version}
AppPublisher=PhotoMesa (unofficial FilmCraft edition)
DefaultDirName={localappdata}\Programs\PhotoMesa
DisableProgramGroupPage=yes
DisableDirPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
SetupIconFile=..\..\assets\app-icon\photomesa.ico
UninstallDisplayIcon={app}\PhotoMesa.exe
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes
RestartApplications=no
OutputDir={#OutDir}
OutputBaseFilename=PhotoMesa-Instalador

[Languages]
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"

[Files]
Source: "{#Stage}\*"; DestDir: "{app}"; Excludes: "\Exemplos,\data"; Flags: ignoreversion recursesubdirs
; The examples are the user's to change, so an update does not put them back over an edit.
Source: "{#Stage}\Exemplos\*"; DestDir: "{app}\Exemplos"; Flags: onlyifdoesntexist uninsneveruninstall

[Icons]
Name: "{autoprograms}\PhotoMesa"; Filename: "{app}\PhotoMesa.exe"; WorkingDir: "{app}"; AppUserModelID: "io.github.photomesa.editor"
Name: "{autodesktop}\PhotoMesa"; Filename: "{app}\PhotoMesa.exe"; WorkingDir: "{app}"; AppUserModelID: "io.github.photomesa.editor"; Tasks: desktopicon

[Run]
Filename: "{app}\PhotoMesa.exe"; Description: "{cm:LaunchProgram,PhotoMesa}"; Flags: nowait postinstall skipifsilent
