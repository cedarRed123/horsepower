#define MyAppName "HorsePower"
#define MyAppVersion "0.1.10"
#define MyAppExeName "horsepower.exe"

[Setup]
AppId={{8F3C2A71-6B14-4E9A-9C2D-8A1B2C3D4E5F}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher=HorsePower
VersionInfoVersion={#MyAppVersion}
VersionInfoProductVersion={#MyAppVersion}
DefaultDirName={autopf}\HorsePower
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
DisableDirPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=HorsePowerSetup
SetupIconFile=..\assets\horsepower.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName}
LicenseFile=..\LICENSE
Compression=lzma
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
UsePreviousAppDir=yes
MinVersion=10.0.22000

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Files]
Source: "stage\horsepower.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "stage\hp-control.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "tasks.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
; Same Start menu entry as install.ps1: hide the schtasks console and run the elevated task.
Name: "{autoprograms}\HorsePower"; Filename: "{sys}\conhost.exe"; Parameters: "--headless {sys}\schtasks.exe /run /tn HorsePower"; IconFilename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"

[InstallDelete]
; Earlier install.ps1 copies put the shortcut in the current user's Start menu.
Type: files; Name: "{userprograms}\HorsePower.lnk"
Type: files; Name: "{userprograms}\HP Performance.lnk"

[Run]
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\tasks.ps1"" -Dir ""{app}"""; Flags: runhidden waituntilterminated
Filename: "{sys}\schtasks.exe"; Parameters: "/run /tn HorsePower"; Description: "Open HorsePower"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\tasks.ps1"" -Dir ""{app}"" -Uninstall"; Flags: runhidden waituntilterminated; RunOnceId: "RestoreAndRemoveTasks"

[UninstallDelete]
Type: files; Name: "{userprograms}\HorsePower.lnk"
Type: files; Name: "{userprograms}\HP Performance.lnk"
Type: filesandordirs; Name: "{app}"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  { Stop a running copy so the Program Files binaries can be replaced. }
  Exec(ExpandConstant('{sys}\schtasks.exe'), '/end /tn HorsePower', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec(ExpandConstant('{sys}\schtasks.exe'), '/end /tn "HorsePower Background"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM horsepower.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM hp-control.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Result := '';
end;
