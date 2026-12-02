; termwall installer (Inno Setup 6). Built by installer\build.ps1, which builds termwall.exe and
; termwallw.exe (the same program without a console window) and stages them with the page into
; build\stage first. Per-user install, no admin rights:
; %LOCALAPPDATA%\Programs\termwall. Silent installs (winget) work with /VERYSILENT.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{6F1D2C0B-8E54-4C47-9B6A-3C2E7D9F4A11}
AppName=termwall
AppVersion={#AppVersion}
AppVerName=termwall {#AppVersion}
AppPublisher=PantoYT
AppPublisherURL=https://github.com/PantoYT/termwall
AppSupportURL=https://github.com/PantoYT/termwall/issues
AppUpdatesURL=https://github.com/PantoYT/termwall/releases
VersionInfoVersion={#AppVersion}
VersionInfoProductName=termwall
VersionInfoProductTextVersion={#AppVersion}
VersionInfoCompany=PantoYT
VersionInfoDescription=termwall setup
VersionInfoCopyright=Copyright PantoYT, MIT License
DefaultDirName={autopf}\termwall
DisableDirPage=auto
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile=..\LICENSE
OutputDir=..\build
OutputBaseFilename=termwall-setup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
UninstallDisplayName=termwall
UninstallDisplayIcon={app}\termwall.exe
CloseApplications=force
ChangesEnvironment=yes
RestartApplications=no
; the checkbox shows what is on now, not what was ticked last time
UsePreviousTasks=no
#ifdef SignedUninstallerDir
; build.ps1 -Sign: the uninstaller is signed outside Inno Setup, between two runs of the compiler
SignedUninstaller=yes
SignedUninstallerDir={#SignedUninstallerDir}
#endif

[Messages]
FinishedLabel=Setup has finished installing [name] on your computer.%n%nThe termwall command works in terminals opened from now on: close every open terminal window (all of Windows Terminal, not just a tab) and open a new one.%n%ntermwall settings changes how it looks.

[Tasks]
; Ticked by HostByDefault below in a wizard somebody sees. Silent: only with /TASKS="host"
Name: "host"; Description: "Show termwall on the desktop, behind the icons, without Wallpaper Engine or Lively"; Flags: unchecked

[InstallDelete]
; an update from 2.x, which ran on its own Python: that Python and the script go
Type: filesandordirs; Name: "{app}\python"
Type: filesandordirs; Name: "{app}\__pycache__"
Type: files; Name: "{app}\termwall_api.py"
Type: files; Name: "{app}\termwall.cmd"
Type: files; Name: "{app}\termwall-api.vbs"

[Files]
Source: "..\build\stage\*"; DestDir: "{app}"; Flags: recursesubdirs createallsubdirs ignoreversion

[Run]
; Wallpaper Engine lists termwall from a junction in its projects folder (skipped if WE isn't there)
Filename: "{app}\termwall.exe"; Parameters: "--link-we"; Flags: runhidden waituntilterminated
; and Lively Wallpaper's library (skipped if Lively isn't there)
Filename: "{app}\termwall.exe"; Parameters: "--link-lively"; Flags: runhidden waituntilterminated
; The start at logon (a scheduled task, or the Run entry where Windows refuses one: src/autostart.rs),
; the desktop host, and what has to run now. A silent first install (winget) starts nothing, so
; nothing long-running is left behind for an unattended installer to wait on; an update starts
; again what it closed.
Filename: "{app}\termwall.exe"; Parameters: "--after-install {code:AfterInstallArgs}"; Flags: runhidden waituntilterminated; \
  StatusMsg: "Starting termwall..."

[UninstallRun]
Filename: "{app}\termwall.exe"; Parameters: "--autostart remove"; Flags: runhidden waituntilterminated; RunOnceId: "autostart"
Filename: "{app}\termwall.exe"; Parameters: "--stop"; Flags: runhidden waituntilterminated; RunOnceId: "stop"
Filename: "{app}\termwall.exe"; Parameters: "--unlink-we"; Flags: runhidden waituntilterminated; RunOnceId: "unlinkwe"
Filename: "{app}\termwall.exe"; Parameters: "--unlink-lively"; Flags: runhidden waituntilterminated; RunOnceId: "unlinklively"

[UninstallDelete]
Type: files; Name: "{app}\token.js"
Type: files; Name: "{app}\theme.json"
Type: files; Name: "{app}\termwall.json"
Type: files; Name: "{app}\termwall.json.old"
Type: files; Name: "{app}\termwall.toml"
Type: files; Name: "{app}\share.json"
Type: files; Name: "{app}\update.json"
Type: files; Name: "{app}\aero.json"
Type: filesandordirs; Name: "{app}\selftest-tmp"

[Code]
const
  EnvKey = 'Environment';
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{6F1D2C0B-8E54-4C47-9B6A-3C2E7D9F4A11}_is1';
  WebView2Key = 'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';

var
  Upgrade, ServerRan, HostRan, TaskSet: Boolean;

function InitializeSetup(): Boolean;
begin
  // installed before: this is an update (termwall update runs this silently)
  Upgrade := RegKeyExists(HKCU, UninstallKey) or RegKeyExists(HKLM, UninstallKey);
  Result := True;
end;

// ── the checkbox ──

function HasWallpaperApp(): Boolean;
var
  Installed: Cardinal;
  Found: TFindRec;
begin
  Result := RegQueryDWordValue(HKCU, 'Software\Valve\Steam\Apps\431960', 'Installed', Installed) and (Installed = 1);
  if Result then exit;
  Result := DirExists(ExpandConstant('{localappdata}\Lively Wallpaper')) or
            DirExists(ExpandConstant('{localappdata}\Programs\Lively Wallpaper'));
  if Result then exit;
  Result := FindFirst(ExpandConstant('{localappdata}\Packages\12030rocksdanister.LivelyWallpaper_*'), Found);
  if Result then FindClose(Found);
end;

function HasWebView2(): Boolean;
var
  Version: string;
begin
  Result := (RegQueryStringValue(HKLM32, WebView2Key, 'pv', Version) or RegQueryStringValue(HKCU, WebView2Key, 'pv', Version))
            and (Version <> '') and (Version <> '0.0.0.0');
end;

// Is the host on in the copy being updated? 3.1.0 and older kept it under Run and don't know the question.
function HostIsOn(): Boolean;
var
  Dir: string;
  Code: Integer;
begin
  Result := RegValueExists(HKCU, RunKey, 'termwall-host');
  if Result or not RegQueryStringValue(HKCU, UninstallKey, 'InstallLocation', Dir) then exit;
  Result := Exec(AddBackslash(Dir) + 'termwall.exe', '--autostart host-is-on', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

// An update shows what is on. A first install ticks it when nothing else on this PC would show
// termwall: without Wallpaper Engine or Lively the server alone is a wallpaper nobody sees.
function HostByDefault(): Boolean;
begin
  if Upgrade then Result := HostIsOn() else Result := not HasWallpaperApp() and HasWebView2();
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if (CurPageID = wpSelectTasks) and not TaskSet and not WizardSilent then begin
    TaskSet := True;
    if HostByDefault() then WizardSelectTasks('host') else WizardSelectTasks('!host');
  end;
end;

// What setup changes besides its own folder, before it does
function UpdateReadyMemo(Space, NewLine, MemoUserInfoInfo, MemoDirInfo, MemoTypeInfo, MemoComponentsInfo, MemoGroupInfo, MemoTasksInfo: string): string;
begin
  Result := MemoDirInfo + NewLine + NewLine;
  if MemoTasksInfo <> '' then Result := Result + MemoTasksInfo + NewLine + NewLine;
  Result := Result + 'Setup also:' + NewLine +
    Space + 'starts termwall''s stats server (this PC only) at logon: termwall autostart off' + NewLine +
    Space + 'puts the termwall command on your PATH' + NewLine +
    Space + 'adds termwall to Wallpaper Engine''s and Lively''s lists, if you have them' + NewLine +
    'Uninstalling takes all of it back.';
end;

// ── what runs now is closed for the new files and has to come back ──

procedure FindRunning();
var
  Locator, Wmi, List, Item, Line: Variant;
  I, Count: Integer;
  Cmd: string;
begin
  try
    Locator := CreateOleObject('WbemScripting.SWbemLocator');
    Wmi := Locator.ConnectServer('', 'root\cimv2');
    List := Wmi.ExecQuery('SELECT CommandLine FROM Win32_Process WHERE Name = ''termwallw.exe'' OR Name = ''termwall.exe''');
    Count := List.Count;
    for I := 0 to Count - 1 do begin
      Item := List.ItemIndex(I);
      Line := Item.CommandLine;
      if not VarIsNull(Line) then begin
        Cmd := Line;
        Cmd := Lowercase(Cmd);
        if Pos(' host', Cmd) > 0 then HostRan := True
        else if (Pos(' --', Cmd) = 0) and (Pos(' update', Cmd) = 0) and (Pos(' settings', Cmd) = 0) then ServerRan := True;
      end;
    end;
  except
    ServerRan := True;  // can't tell: an update then starts the server, as it did before 3.1.1
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): string;
begin
  if Upgrade then FindRunning();
  Result := '';
end;

function AfterInstallArgs(Param: string): string;
begin
  if Upgrade then Result := 'update' else Result := 'first';
  if WizardSilent then Result := Result + ' silent';
  if WizardIsTaskSelected('host') then Result := Result + ' host=on'
  else if not WizardSilent then Result := Result + ' host=off';
  if ServerRan then Result := Result + ' ran=server';
  if HostRan then Result := Result + ' ran=host';
end;

// `termwall` in new terminals: {app} on the user's PATH (termwall.exe lives there)
procedure PathAdd(Dir: string);
var
  Paths: string;
begin
  if not RegQueryStringValue(HKCU, EnvKey, 'Path', Paths) then Paths := '';
  if Pos(';' + Uppercase(Dir) + ';', ';' + Uppercase(Paths) + ';') > 0 then exit;
  if (Paths <> '') and (Copy(Paths, Length(Paths), 1) <> ';') then Paths := Paths + ';';
  RegWriteExpandStringValue(HKCU, EnvKey, 'Path', Paths + Dir);
end;

procedure PathRemove(Dir: string);
var
  Paths: string;
  P: Integer;
begin
  if not RegQueryStringValue(HKCU, EnvKey, 'Path', Paths) then exit;
  Paths := ';' + Paths + ';';
  P := Pos(';' + Uppercase(Dir) + ';', Uppercase(Paths));
  if P = 0 then exit;
  Delete(Paths, P, Length(Dir) + 1);
  Paths := Copy(Paths, 2, Length(Paths) - 2);
  RegWriteExpandStringValue(HKCU, EnvKey, 'Path', Paths);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then PathAdd(ExpandConstant('{app}'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then PathRemove(ExpandConstant('{app}'));
end;
