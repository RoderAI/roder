#define AppDir "{app}\versions\" + FlashVersion
#define Exe AppDir + "\bin\roder-flash.exe"

[Setup]
AppId=sh.roder.flash
AppName=Roder Flash
AppVersion={#FlashVersion}
VersionInfoVersion={#FlashVersion}.0
AppPublisher=Roder
AppPublisherURL=https://roder.sh/
AppUpdatesURL=https://dl.roder.sh/
DefaultDirName={localappdata}\Programs\Roder Flash
PrivilegesRequired=lowest
UseSetupLdr=x64
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
WizardStyle=modern
SetupIconFile={#Payload}\Flash.ico
UninstallDisplayIcon={#AppDir}\Flash.ico
OutputBaseFilename=Roder-Flash-Setup-x64
Compression=lzma2/fast
SolidCompression=yes
CloseApplications=no

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
; Keep running workspace servers on their original executable during upgrades.
Source: "{#Payload}\*"; DestDir: "{#AppDir}"; Flags: ignoreversion recursesubdirs uninsrestartdelete

[Icons]
Name: "{userprograms}\Roder Flash"; Filename: "{#Exe}"; WorkingDir: "{#AppDir}\bin"; IconFilename: "{#AppDir}\Flash.ico"
Name: "{userdesktop}\Roder Flash"; Filename: "{#Exe}"; WorkingDir: "{#AppDir}\bin"; IconFilename: "{#AppDir}\Flash.ico"; Tasks: desktopicon

[Run]
Filename: "{#Exe}"; WorkingDir: "{#AppDir}\bin"; Description: "{cm:LaunchProgram,Roder Flash}"; Flags: nowait postinstall skipifsilent
