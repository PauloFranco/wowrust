[Setup]
AppId={{B4E7A2D1-9C4F-4E8A-B612-7E5A9C1D4F01}
AppName=WowRust
AppVersion=0.6.0
AppVerName=WowRust 0.6.0
AppPublisher=WowRust
DefaultDirName={commonpf32}\WowRust
DefaultGroupName=WowRust
PrivilegesRequired=admin
DisableDirPage=no
UsePreviousAppDir=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
OutputDir=dist
OutputBaseFilename=WowRust-Setup-0.6.0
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
Name: "{autoprograms}\WowRust"; Filename: "{app}\WowRust.exe"
Name: "{autoprograms}\Uninstall WowRust"; Filename: "{uninstallexe}"
Name: "{autodesktop}\WowRust"; Filename: "{app}\WowRust.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\WowRust.exe"; Description: "{cm:LaunchProgram,WowRust}"; Flags: nowait postinstall skipifsilent runasoriginaluser
Filename: "{app}\WowRust.exe"; Parameters: "--updated"; Flags: nowait runasoriginaluser; Check: WizardSilent
