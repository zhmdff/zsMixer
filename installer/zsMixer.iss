#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

#ifndef BuildDir
  #define BuildDir "..\dist"
#endif

[Setup]
AppId={{97048415-4A4D-4EE9-B29B-7301CC2B8F16}
AppName=zsMixer
AppVersion={#AppVersion}
AppPublisher=zsMixer
DefaultDirName={localappdata}\Programs\zsMixer
DefaultGroupName=zsMixer
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir={#BuildDir}
OutputBaseFilename=zsMixer-Setup-{#AppVersion}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayName=zsMixer
Uninstallable=yes
; Held by the running app (single-instance plugin), so Setup asks to close it.
AppMutex=com.zsmixer.desktop-sim

[Tasks]
Name: "startup"; Description: "Start zsMixer when Windows starts"; GroupDescription: "Startup:"
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked

[Files]
Source: "{#BuildDir}\zsMixer.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BuildDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BuildDir}\config.example.toml"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\zsMixer"; Filename: "{app}\zsMixer.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\zsMixer"; Filename: "{app}\zsMixer.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "zsMixer"; ValueData: """{app}\zsMixer.exe"" --background"; Tasks: startup
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "zsMixer"; Flags: deletevalue; Tasks: not startup

[Run]
Filename: "{app}\zsMixer.exe"; Description: "Launch zsMixer"; WorkingDir: "{app}"; Flags: postinstall nowait skipifsilent

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';

var
  StartupChecked: Boolean;

{ False for fresh installs and for builds that predate the startup task. }
function StartupTaskOffered: Boolean;
var
  Key, Selected, Deselected: String;
begin
  Key := 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{97048415-4A4D-4EE9-B29B-7301CC2B8F16}_is1';
  Selected := '';
  Deselected := '';
  RegQueryStringValue(HKEY_CURRENT_USER, Key, 'Inno Setup: Selected Tasks', Selected);
  RegQueryStringValue(HKEY_CURRENT_USER, Key, 'Inno Setup: Deselected Tasks', Deselected);
  Result := Pos('startup', Selected + ',' + Deselected) > 0;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  { On upgrade, the registry (which the tray menu edits) wins over the remembered task. }
  if (CurPageID = wpSelectTasks) and not StartupChecked then
  begin
    StartupChecked := True;
    if StartupTaskOffered then
    begin
      if RegValueExists(HKEY_CURRENT_USER, RunKey, 'zsMixer') then
        WizardSelectTasks('startup')
      else
        WizardSelectTasks('!startup');
    end;
  end;
end;

{ Covers values written by the tray menu as well as by Setup. }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    RegDeleteValue(HKEY_CURRENT_USER, RunKey, 'zsMixer');
end;
