#ifndef Payload
  #error Pass the verified staging directory from scripts/package.ps1
#endif
[Setup]
#ifdef SignObsidiana
SignTool=ObsidianaPublisher
SignedUninstaller=yes
#endif
AppName=Obsidiana
AppVersion={#Version}
AppVerName=Obsidiana {#Version}
VersionInfoVersion={#WinVersion}
VersionInfoProductName=Obsidiana
VersionInfoDescription=Obsidiana Setup
AppPublisher=Obsidiana contributors
AppPublisherURL=https://github.com/AshBergamo/Ilha
AppSupportURL=https://github.com/AshBergamo/Ilha/issues
AppUpdatesURL=https://github.com/AshBergamo/Ilha/releases
PrivilegesRequired=lowest
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.17763
DefaultDirName={localappdata}\Programs\Obsidiana
DisableProgramGroupPage=yes
DisableDirPage=yes
DisableWelcomePage=no
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
SetupIconFile={#Icon}
WizardImageFile={#WizardDir}\welcome.bmp
WizardSmallImageFile={#WizardDir}\header.bmp
WizardImageAlphaFormat=defined
UninstallDisplayIcon={app}\Obsidiana.exe
CloseApplications=no
RestartApplications=no
SetupLogging=no
UsePreviousPrivileges=no
#ifdef Trial
AppId=Obsidiana.LocalFixture.{#Trial}
CreateUninstallRegKey=no
UsePreviousAppDir=no
UsePreviousLanguage=no
#else
AppId=Obsidiana.Windows.x64
AppMutex=Local\IlhaPessoal-v1
UsePreviousAppDir=yes
#endif

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[CustomMessages]
english.OpenApp=Open Obsidiana
brazilianportuguese.OpenApp=Abrir Obsidiana
english.StartOnLogin=Start Obsidiana when I sign in
brazilianportuguese.StartOnLogin=Iniciar a Obsidiana ao entrar no Windows
english.ForeignFolder=Choose a dedicated Obsidiana installation folder.
brazilianportuguese.ForeignFolder=Use uma pasta exclusiva para instalar a Obsidiana.

[Files]
; Only files copied into a fresh directory by the explicit package manifest.
Source: "obsidiana.install"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

#ifndef Trial
[Icons]
Name: "{userprograms}\Obsidiana"; Filename: "{app}\Obsidiana.exe"; WorkingDir: "{app}"

[Tasks]
Name: "login"; Description: "{cm:StartOnLogin}"; Flags: unchecked; Check: CanAddLogin

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "IlhaPessoal.Obsidiana"; ValueData: """{app}\Obsidiana.exe"" --login"; Tasks: login; Flags: createvalueifdoesntexist

[Run]
Filename: "{app}\Obsidiana.exe"; Description: "{cm:OpenApp}"; Flags: postinstall nowait skipifsilent
#endif

[Code]
const
  RunPath = 'Software\Microsoft\Windows\CurrentVersion\Run';
  RunName = 'IlhaPessoal.Obsidiana';

function CanAddLogin: Boolean;
begin
  Result := not RegValueExists(HKCU, RunPath, RunName);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Entry: TFindRec;
  Marker: AnsiString;
  Dir: String;
begin
  Result := '';
#ifdef Trial
  if CompareText(ExpandConstant('{app}'), '{#TrialPath}') <> 0 then
    Result := 'The test build can only install into its isolated directory.';
#endif
  Dir := AddBackslash(ExpandConstant('{app}'));
  if LoadStringFromFile(Dir + 'obsidiana.install', Marker) and
     (Trim(String(Marker)) = 'Obsidiana.Windows.x64') then Exit;
  if FindFirst(Dir + '*', Entry) then
  begin
    try
      repeat
        if (Entry.Name <> '.') and (Entry.Name <> '..') then
        begin
          Result := CustomMessage('ForeignFolder');
          Exit;
        end;
      until not FindNext(Entry);
    finally
      FindClose(Entry);
    end;
  end;
end;

#ifndef Trial
procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Value, Expected: String;
begin
  if Step <> usUninstall then Exit;
  Expected := '"' + ExpandConstant('{app}\Obsidiana.exe') + '" --login';
  if RegQueryStringValue(HKCU, RunPath, RunName, Value) and
      (CompareText(Value, Expected) = 0) then
    RegDeleteValue(HKCU, RunPath, RunName);
end;
#endif
