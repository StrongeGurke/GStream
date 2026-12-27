; Built by scripts/package.ps1. Installs for the current user, so no administrator rights are needed.
#ifndef Version
  #define Version "0.0.0"
#endif

[Setup]
AppId={{6B0E7C1B-6F0B-4C43-9C41-0B8D3C3D7A52}
AppName=GStream
AppVersion={#Version}
AppVerName=GStream {#Version}
AppPublisher=StrongeGurke
AppPublisherURL=https://github.com/StrongeGurke/GStream
AppSupportURL=https://github.com/StrongeGurke/GStream/issues
AppUpdatesURL=https://github.com/StrongeGurke/GStream/releases
VersionInfoVersion={#Version}
DefaultDirName={autopf}\GStream
DisableProgramGroupPage=yes
DisableDirPage=auto
DisableReadyPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
SourceDir=..
OutputDir=dist
OutputBaseFilename=GStream-{#Version}-setup-x64
SetupIconFile=assets\icon.ico
UninstallDisplayIcon={app}\GStream.exe
WizardStyle=modern dark
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"

[Files]
Source: "target\package\GStream\*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{autoprograms}\GStream"; Filename: "{app}\GStream.exe"
Name: "{autodesktop}\GStream"; Filename: "{app}\GStream.exe"; Tasks: desktopicon

[UninstallDelete]
; Left by an update that was interrupted.
Type: filesandordirs; Name: "{app}\.update"

[Run]
Filename: "{app}\GStream.exe"; Description: "{cm:LaunchProgram,GStream}"; Flags: nowait postinstall skipifsilent

[Code]
{ GStream starts the uninstaller itself and passes its process id: wait until it has closed. }
function InitializeUninstall: Boolean;
var
  Code: Integer;
  Pid: String;
begin
  Result := True;
  Pid := ExpandConstant('{param:WAITPID|}');
  if Pid <> '' then
    Result := Exec(ExpandConstant('{app}\GStream.exe'), '--wait ' + Pid, '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Code: Integer;
begin
  if Step <> usUninstall then
    exit;
  { "Complete uninstall" in the app, which has asked already. }
  if ExpandConstant('{param:PURGE|0}') = '1' then
    Exec(ExpandConstant('{app}\GStream.exe'), '--reset', '', SW_HIDE, ewWaitUntilTerminated, Code)
  else if not UninstallSilent then
    if MsgBox('Also remove your GStream settings and saved sign-ins?', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      Exec(ExpandConstant('{app}\GStream.exe'), '--reset', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;
