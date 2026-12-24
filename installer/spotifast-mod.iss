; Instalador de Spotifast con el mod, hecho con Inno Setup 6 en el workflow
; del repositorio a partir del spotifast.exe de cada release:
;
;   iscc /DVersion=<release> /DBinary=...\spotifast.exe /DAppSource=...\app
;        /DOutputDir=dist installer\spotifast-mod.iss
;
; No pide permisos de administrador: instala en la carpeta Programs del
; usuario, como el instalador oficial, con acceso en Inicio y en el
; escritorio. A partir de ahí el propio programa se actualiza solo desde las
; releases de servidorfalangas/spotifast-mod.

#ifndef Version
  #error Falta /DVersion
#endif
#ifndef Binary
  #error Falta /DBinary
#endif
#ifndef AppSource
  #error Falta /DAppSource (la copia de crmne/spotifast)
#endif
#ifndef OutputDir
  #error Falta /DOutputDir
#endif

#define AppName "Spotifast"
#define AppExeName "spotifast.exe"
#define AppIdentity "SpotifastMod"

[Setup]
; No cambiar nunca: así Windows sabe que es el mismo programa al reinstalar.
AppId={{E308B050-3B22-4A9C-A603-4B57CBF3C2A9}
AppName={#AppName}
AppVersion={#Version}
AppVerName={#AppName} (mod) {#Version}
AppPublisher=servidorfalangas
AppPublisherURL=https://github.com/servidorfalangas/spotifast-mod
AppSupportURL=https://github.com/servidorfalangas/spotifast-mod
DefaultDirName={localappdata}\Programs\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
DisableDirPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
LicenseFile={#AppSource}\LICENSE
OutputDir={#OutputDir}
OutputBaseFilename=SpotifastMod-Setup
SetupIconFile={#AppSource}\packaging\windows\spotifast.ico
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
UninstallDisplayIcon={app}\{#AppExeName}
UninstallDisplayName={#AppName} (mod)

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "desktopicon"; Description: "Crear un acceso directo en el escritorio"; GroupDescription: "Accesos directos:"

[Files]
Source: "{#Binary}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#AppSource}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExeName}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Registry]
; Los enlaces de Spotify (spotify:track:…) se abren en Spotifast, solo para
; este usuario, como hace el instalador oficial.
Root: HKCU; Subkey: "Software\Classes\spotify"; ValueType: string; ValueName: ""; ValueData: "URL:Spotify link"
Root: HKCU; Subkey: "Software\Classes\spotify"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\spotify\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExeName}"",0"
Root: HKCU; Subkey: "Software\Classes\spotify\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExeName}"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\{#AppIdentity}.spotify"; ValueType: string; ValueName: ""; ValueData: "URL:Spotify link"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\{#AppIdentity}.spotify"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\{#AppIdentity}.spotify\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExeName}"",0"
Root: HKCU; Subkey: "Software\Classes\{#AppIdentity}.spotify\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExeName}"" ""%1"""
Root: HKCU; Subkey: "Software\{#AppIdentity}\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#AppName}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\{#AppIdentity}\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Spotifast con el mod"
Root: HKCU; Subkey: "Software\{#AppIdentity}\Capabilities\URLAssociations"; ValueType: string; ValueName: "spotify"; ValueData: "{#AppIdentity}.spotify"
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "{#AppIdentity}"; ValueData: "Software\{#AppIdentity}\Capabilities"; Flags: uninsdeletevalue

[UninstallDelete]
; Lo que deja el actualizador del mod al cambiar de versión.
Type: files; Name: "{app}\spotifast.old.exe"
Type: files; Name: "{app}\spotifast.new.exe"
Type: files; Name: "{app}\spotifast.prev.exe"
Type: files; Name: "{app}\mod-update.json"
Type: files; Name: "{app}\mod-version.txt"

[Run]
Filename: "{app}\{#AppExeName}"; Description: "Abrir Spotifast"; Flags: nowait postinstall skipifsilent

[Code]
// El enlace spotify: lo comparte con lo que también abra esos enlaces (el
// Spotify oficial), así que al desinstalar solo se quita si apunta aquí.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Command: String;
  Exe: String;
begin
  if CurUninstallStep <> usUninstall then
    Exit;
  if not RegQueryStringValue(HKCU, 'Software\Classes\spotify\shell\open\command', '', Command) then
    Exit;
  Exe := Lowercase(ExpandConstant('{app}\{#AppExeName}'));
  if Pos(Exe, Lowercase(Command)) > 0 then
    RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Classes\spotify');
end;
