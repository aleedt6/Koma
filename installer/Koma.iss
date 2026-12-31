; Instalador de Koma (Inno Setup 6 o superior).
;
; Compilación local:
;   ISCC.exe installer\Koma.iss /DAppVersion=1.0.0 /DSourceDir=..\staging
;
; `SourceDir` debe contener Koma.exe y libmpv-2.dll.
; El instalador es por usuario por defecto (sin UAC): instala en %LOCALAPPDATA%\Programs\Koma.
; La instalación silenciosa (/VERYSILENT /SUPPRESSMSGBOXES /NORESTART) vuelve a abrir Koma al
; terminar, que es lo que usa el actualizador automático de la propia aplicación.

#ifndef AppVersion
  #define AppVersion "1.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\staging"
#endif

#define AppName "Koma"
#define AppExe "Koma.exe"
#define AppPublisher "Koma"
#define AppURL "https://github.com/aleedt6/Koma"

[Setup]
; AppId fijo: identifica la instalación para actualizaciones y desinstalación.
AppId={{B7E4D2A1-3C5F-4E8B-9A6D-2F1C0B7E4D2A}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}/issues
AppUpdatesURL={#AppURL}/releases
VersionInfoVersion={#AppVersion}
VersionInfoProductName=Koma
VersionInfoProductVersion={#AppVersion}
VersionInfoCompany=Koma
VersionInfoDescription=Instalador de Koma
DefaultDirName={autopf}\Koma
DefaultGroupName=Koma
DisableProgramGroupPage=yes
DisableWelcomePage=no
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\artifacts
OutputBaseFilename=Koma-Setup-{#AppVersion}
SetupIconFile=..\assets\icons\koma.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
AppMutex=KomaAppMutex
SetupLogging=yes

[Languages]
; Inno Setup incluye el español como idioma oficial (Languages\Spanish.isl).
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "desktopicon"; Description: "Crear un acceso directo en el escritorio"; GroupDescription: "Accesos directos:"; Flags: unchecked

[Files]
Source: "{#SourceDir}\Koma.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\libmpv-2.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; DestName: "LEEME.md"; Flags: ignoreversion

[Icons]
Name: "{group}\Koma"; Filename: "{app}\{#AppExe}"
Name: "{group}\Desinstalar Koma"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Koma"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
; Sin `skipifsilent`: en una actualización silenciosa el instalador vuelve a abrir Koma al
; terminar; en una instalación normal aparece la casilla «Iniciar Koma».
Filename: "{app}\{#AppExe}"; Description: "Iniciar Koma"; Flags: nowait postinstall
