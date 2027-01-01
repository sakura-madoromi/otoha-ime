; Windows x64 TSF 社区前端。资源在打包时准备，安装和卸载均不联网。
; 许可证：GPL-3.0-or-later
[Setup]
AppId={{8173CE6C-1C0B-41E9-B3F4-857FC04E9689}
AppName=音羽全拼 (Otoha)
AppVersion={#AppVersion}
AppPublisher=Otoha Windows 社区前端
AppSupportURL=https://github.com/sakura-madoromi/otoha-ime/issues
DefaultDirName={commonpf64}\OtohaTSF
UsePreviousAppDir=no
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableWelcomePage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0
WizardStyle=modern
Compression=lzma2/fast
SolidCompression=yes
OutputDir={#Out}
OutputBaseFilename=Otoha-TSF-{#AppVersion}-x64
UninstallDisplayName=音羽全拼 (Otoha) · Windows x64
CloseApplications=no
RestartApplications=no
AllowCancelDuringInstall=no

[Messages]
SetupAppTitle=音羽安装程序
SetupWindowTitle=安装 %1
ButtonInstall=安装音羽(&I)
ButtonCancel=取消
ButtonFinish=完成
ButtonYes=是(&Y)
ButtonNo=否(&N)
WizardReady=安装音羽全拼
ReadyLabel1=离线安装 Windows x64 社区版，包含输入法、模型、工具箱和试打窗口。
ReadyLabel2b=点击安装后将为当前用户启用音羽，保留原来的默认输入法。
ReadyMemoDir=安装位置
WizardInstalling=正在安装音羽
InstallingLabel=正在准备本地模型和输入法服务，请稍候。
StatusCreateDirs=正在创建目录…
StatusExtractFiles=正在解压文件…
StatusCreateIcons=正在创建开始菜单快捷方式…
StatusRegisterFiles=正在注册输入法…
StatusSavingUninstall=正在准备卸载程序…
StatusRunProgram=正在启用音羽…
StatusRollback=正在撤销未完成的安装…
FinishedHeadingLabel=音羽已安装
FinishedLabel=按 Win + 空格切换到「音羽全拼 (Otoha)」。%n%n在开始菜单搜索「音羽」即可打开工具箱或试打窗口。更新后请重开已经加载旧版的应用。
ClickFinish=点击完成退出。
UninstallAppTitle=卸载音羽
UninstallAppFullTitle=卸载 %1
WizardUninstalling=正在卸载音羽
ConfirmUninstall=确定移除 %1 吗？本机设置和学习库将保留。
UninstallStatusLabel=正在移除 %1，请稍候。
StatusUninstalling=正在移除 %1…
UninstalledAll=已移除 %1。

[Files]
; 只打包明确列出的文件，不递归收集构建目录、用户设置或密钥。
Source: "{#Bin}\otoha-tsf-engine.exe"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "{#Bin}\otoha-profile.exe"; DestDir: "{app}"; Flags: ignoreversion uninsrestartdelete
Source: "{#Bin}\otoha-preview.exe"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "{#Bin}\Otoha-Settings.exe"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "{#Bin}\Microsoft.Web.WebView2.Core.dll"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "{#Bin}\Microsoft.Web.WebView2.WinForms.dll"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "{#Bin}\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "{#Bin}\LICENSE-WebView2.txt"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "{#Bin}\NOTICE-WebView2.txt"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "{#Bin}\LICENSE-Geist.txt"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "{#Bin}\LICENSE-GeistMono.txt"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "{#Model}\manifest.json"; DestDir: "{app}\model.omp"; Flags: ignoreversion
Source: "{#Model}\lexicon.olex"; DestDir: "{app}\model.omp"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "{#Model}\weights.safetensors"; DestDir: "{app}\model.omp"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "{#Model}\LICENSE-LEXICON.txt"; DestDir: "{app}\model.omp"; Flags: ignoreversion
Source: "{#Model}\LICENSE-NEURAL.txt"; DestDir: "{app}\model.omp"; Flags: ignoreversion
Source: "{#Model}\NOTICE"; DestDir: "{app}\model.omp"; Flags: ignoreversion
Source: "{#Model}\MODEL_CARD.md"; DestDir: "{app}\model.omp"; Flags: ignoreversion skipifsourcedoesntexist
Source: "{#Model}\COMPLETE"; DestDir: "{app}\model.omp"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\NOTICE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\packaging\licenses\LICENSE-APACHE-2.0.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Bin}\otoha-tsf.dll"; DestDir: "{app}"; Flags: 64bit regserver ignoreversion restartreplace uninsrestartdelete

[Icons]
Name: "{commonprograms}\音羽\音羽工具箱"; Filename: "{app}\Otoha-Settings.exe"
Name: "{commonprograms}\音羽\音羽试打"; Filename: "{app}\otoha-preview.exe"

[UninstallRun]
Filename: "{app}\otoha-profile.exe"; Parameters: "--disable-installed"; Flags: runhidden waituntilterminated skipifdoesntexist; RunOnceId: "OtohaDisable"

[Code]
function GetFileAttributes(Path: String): LongWord;
  external 'GetFileAttributesW@kernel32.dll stdcall';

function Redirected(Path: String): Boolean;
var Attr: LongWord;
begin
  Attr := GetFileAttributes(Path);
  Result := (Attr <> $FFFFFFFF) and ((Attr and $400) <> 0);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var Root, Server: String;
begin
  Root := ExpandConstant('{commonpf64}\OtohaTSF');
  Result := '';
  if (CompareText(ExpandConstant('{app}'), Root) <> 0) or Redirected(Root)
     or Redirected(Root + '\model.omp') or Redirected(Root + '\otoha-tsf.dll') then
    Result := '只能安装在未重定向的 Program Files\OtohaTSF 目录。'
  else if FileExists(Root + '\model.omp') then
    Result := '检测到旧版单文件模型。请先将原 model.omp 移至备份目录再安装。'
  else if RegQueryStringValue(HKLM64,
    'SOFTWARE\Classes\CLSID\{505F4F63-1C48-4F62-BAA3-80556DB007EE}\InprocServer32',
    '', Server) and (CompareText(Server, Root + '\otoha-tsf.dll') <> 0) then
    Result := '音羽已注册到其他位置，请先从原位置卸载。';
end;

procedure CurStepChanged(Step: TSetupStep);
var Code: Integer;
begin
  if Step = ssPostInstall then begin
    if not ExecAsOriginalUser(ExpandConstant('{app}\otoha-profile.exe'),
        '--enable-installed', ExpandConstant('{app}'), SW_HIDE, ewWaitUntilTerminated, Code)
       or (Code <> 0) then begin
      Log('音羽已安装，当前用户的键盘启用状态未确认。');
      SuppressibleMsgBox('请在 Windows 语言设置的中文（简体）键盘中添加「音羽全拼 (Otoha)」。',
        mbInformation, MB_OK, IDOK);
    end;
  end;
end;
