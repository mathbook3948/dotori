#ifndef Version
  #error Pass the version with /DVersion=<version>
#endif
#ifndef Source
  #error Pass the folder of the files to install with /DSource=<folder>
#endif
#ifndef Output
  #error Pass the name of the installer with /DOutput=<name>
#endif

[Setup]
AppId={{D47F3C6A-64E0-4761-A130-DAF58D60D734}
AppName=dotori
AppVersion={#Version}
AppVerName=dotori {#Version}
AppPublisher=mathbook3948
AppPublisherURL=https://github.com/mathbook3948/dotori
AppSupportURL=https://github.com/mathbook3948/dotori/issues
AppUpdatesURL=https://github.com/mathbook3948/dotori/releases
VersionInfoVersion={#Version}
DefaultDirName={autopf}\dotori
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
CloseApplications=force
RestartApplications=no
UninstallDisplayName=dotori
UninstallDisplayIcon={app}\dotori.exe
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputBaseFilename={#Output}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "korean"; MessagesFile: "compiler:Languages\Korean.isl"

[Files]
Source: "{#Source}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\dotori"; Filename: "{app}\dotori.exe"; AppUserModelID: "mathbook3948.dotori"

[Run]
Filename: "{app}\dotori.exe"; Description: "{cm:LaunchProgram,dotori}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/F /T /IM dotori.exe"; Flags: runhidden; RunOnceId: "StopDotori"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "dotori"; Flags: uninsdeletevalue dontcreatekey

[Code]
// dotori renames its Start menu shortcut after the assistant and keeps the name it gave in the
// installed apps entry, so the shortcut is found by that name.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Shown: String;
begin
  if (CurUninstallStep = usUninstall) and RegQueryStringValue(HKCU,
    'Software\Microsoft\Windows\CurrentVersion\Uninstall\{D47F3C6A-64E0-4761-A130-DAF58D60D734}_is1',
    'DisplayName', Shown) then
    DeleteFile(ExpandConstant('{userprograms}\') + Shown + '.lnk');
end;
