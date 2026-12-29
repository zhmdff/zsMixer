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

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked

[Files]
Source: "{#BuildDir}\zsMixer.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BuildDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BuildDir}\config.example.toml"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\zsMixer"; Filename: "{app}\zsMixer.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\zsMixer"; Filename: "{app}\zsMixer.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\zsMixer.exe"; Description: "Launch zsMixer"; WorkingDir: "{app}"; Flags: postinstall nowait skipifsilent
