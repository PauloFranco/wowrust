[Setup]
AppId={{B4E7A2D1-9C4F-4E8A-B612-7E5A9C1D4F01}
AppName=WowRust
AppVersion=0.7.0
AppVerName=WowRust 0.7.0
AppPublisher=WowRust
; Per-user only, so silent auto-updates do not show a UAC prompt.
; Do not add PrivilegesRequiredOverridesAllowed.
DefaultDirName={localappdata}\Programs\WowRust
DefaultGroupName=WowRust
PrivilegesRequired=lowest
DisableDirPage=no
UsePreviousAppDir=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
OutputDir=dist
OutputBaseFilename=WowRust-Setup-0.7.0
SetupIconFile=..\assets\wowrust.ico
UninstallDisplayIcon={app}\WowRust.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
AppMutex=Local\WowRustDesktopMutex
CloseApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[InstallDelete]
Type: files; Name: "{app}\*.old"
Type: files; Name: "{app}\*.tmp"
Type: files; Name: "{app}\*.bak"

[Files]
Source: "..\target\release\WowRust.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\WowRust"; Filename: "{app}\WowRust.exe"
Name: "{userprograms}\Uninstall WowRust"; Filename: "{uninstallexe}"
Name: "{userdesktop}\WowRust"; Filename: "{app}\WowRust.exe"; Tasks: desktopicon

; lowest already runs as the installing user, so runasoriginaluser is omitted.
; Under PrivilegesRequired=lowest the flag has no effect.
[Run]
Filename: "{app}\WowRust.exe"; Description: "{cm:LaunchProgram,WowRust}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\WowRust.exe"; Parameters: "--updated"; Flags: nowait; Check: WizardSilent
