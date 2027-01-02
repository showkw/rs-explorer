; Inno Setup 6 installer script for RS File Explorer (Windows 10/11 x64 & ARM64).
; Invoked via scripts/package-windows.ps1 with /DMyAppVersion /DMyArch /DBinDir /DRepoRoot /DOutDir /DOutBaseName.

#ifndef MyAppVersion
  #define MyAppVersion "1.0.0"
#endif
#ifndef MyArch
  #define MyArch "x64"
#endif
#ifndef BinDir
  #define BinDir "..\..\target\release"
#endif
#ifndef RepoRoot
  #define RepoRoot "..\.."
#endif
#ifndef OutDir
  #define OutDir "..\..\dist"
#endif
#ifndef OutBaseName
  #define OutBaseName "rs-explorer-v1.0.0-x64-setup"
#endif

[Setup]
AppId={{5B9E4C2A-8F13-4E7D-A6B2-9C4D1E8F3A01}
AppName=RS File Explorer
AppVersion={#MyAppVersion}
AppVerName=RS File Explorer {#MyAppVersion}
AppPublisher=rs-explorer contributors
AppPublisherURL=https://github.com/showkw/rs-explorer
AppSupportURL=https://github.com/showkw/rs-explorer/issues
AppUpdatesURL=https://github.com/showkw/rs-explorer/releases
DefaultDirName={autopf}\RS File Explorer
DefaultGroupName=RS File Explorer
LicenseFile={#RepoRoot}\LICENSE
OutputDir={#OutDir}
OutputBaseFilename={#OutBaseName}
SetupIconFile={#RepoRoot}\assets\rs-explorer.ico
UninstallDisplayIcon={app}\rs-explorer.exe
UninstallDisplayName=RS File Explorer
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
CloseApplications=force
RestartApplications=yes
#if MyArch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#else
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
#if FileExists(CompilerPath + "Languages\German.isl")
Name: "german"; MessagesFile: "compiler:Languages\German.isl"
#endif
#if FileExists(CompilerPath + "Languages\Japanese.isl")
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"
#endif
#if FileExists(CompilerPath + "Languages\Russian.isl")
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
#endif
#if FileExists(CompilerPath + "Languages\ChineseSimplified.isl")
Name: "chinesesimplified"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
#endif
#if FileExists(CompilerPath + "Languages\ChineseTraditional.isl")
Name: "chinesetraditional"; MessagesFile: "compiler:Languages\ChineseTraditional.isl"
#endif
#if FileExists(CompilerPath + "Languages\Korean.isl")
Name: "korean"; MessagesFile: "compiler:Languages\Korean.isl"
#endif

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#BinDir}\rs-explorer.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BinDir}\bench-probe.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RepoRoot}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RepoRoot}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RepoRoot}\PRIVACY.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RepoRoot}\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\RS File Explorer"; Filename: "{app}\rs-explorer.exe"; AppUserModelID: "showkw.rs-explorer.Desktop"
Name: "{autodesktop}\RS File Explorer"; Filename: "{app}\rs-explorer.exe"; Tasks: desktopicon; AppUserModelID: "showkw.rs-explorer.Desktop"

[Registry]
Root: HKCU; Subkey: "Software\rs-explorer\Install\Setup"; ValueType: string; ValueName: "InstallDir"; ValueData: "{app}"; Flags: uninsdeletekey

[Run]
Filename: "{app}\rs-explorer.exe"; Description: "{cm:LaunchProgram,RS File Explorer}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\rs-explorer.exe"; Flags: nowait skipifnotsilent; Check: IsOtaRelaunchStandard
Filename: "{app}\rs-explorer.exe"; Parameters: "--separate-process"; Flags: nowait skipifnotsilent; Check: IsOtaRelaunchSeparate

[Code]
function HasCmdParam(const SwitchName: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
  begin
    if CompareText(ParamStr(I), SwitchName) = 0 then
    begin
      Result := True;
      Exit;
    end;
  end;
end;

function IsOtaRelaunchStandard: Boolean;
begin
  Result := HasCmdParam('/OTA_RELAUNCH') and (not HasCmdParam('/OTA_SEPARATE'));
end;

function IsOtaRelaunchSeparate: Boolean;
begin
  Result := HasCmdParam('/OTA_RELAUNCH') and HasCmdParam('/OTA_SEPARATE');
end;
