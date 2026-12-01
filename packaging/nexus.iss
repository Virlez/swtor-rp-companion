; Keep AppId, privileges and installation architecture stable across releases.
#ifndef MyAppVersion
  #error Build with scripts/build-installer.ps1
#endif
#define RepoRoot AddBackslash(SourcePath) + ".."

[Setup]
AppId={{85779A24-3B7A-4CDE-951C-969C4BAC3608}
AppName=Nexus RP
AppVersion={#MyAppVersion}
AppPublisher=Andrea Ivaldi (Virlez)
AppPublisherURL=https://github.com/Virlez/swtor-rp-companion
AppSupportURL=https://github.com/Virlez/swtor-rp-companion/issues
AppUpdatesURL=https://github.com/Virlez/swtor-rp-companion/releases
DefaultDirName={localappdata}\Programs\Nexus RP
DefaultGroupName=Nexus RP
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
UsePreviousAppDir=yes
UsePreviousTasks=yes
DisableProgramGroupPage=yes
LicenseFile={#RepoRoot}\LICENSE
SetupIconFile={#RepoRoot}\assets\nexus.ico
UninstallDisplayIcon={app}\Nexus.exe
SourceDir={#PackageDir}
OutputDir={#InstallerOutput}
OutputBaseFilename=Nexus-RP-{#MyAppVersion}-windows-x64-setup
VersionInfoVersion={#MyNumericVersion}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "french"; MessagesFile: "compiler:Languages\French.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "Nexus.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "DEMARRAGE.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "Nexus-RP-source.zip"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Nexus RP"; Filename: "{app}\Nexus.exe"; WorkingDir: "{app}"; AppUserModelID: "NexusRP.Desktop"
Name: "{autodesktop}\Nexus RP"; Filename: "{app}\Nexus.exe"; WorkingDir: "{app}"; AppUserModelID: "NexusRP.Desktop"; Tasks: desktopicon

[Run]
Filename: "{app}\Nexus.exe"; Description: "{cm:LaunchProgram,Nexus RP}"; Flags: nowait postinstall skipifsilent

; User profiles live outside {app}; uninstalling keeps notebooks, notes and settings.
