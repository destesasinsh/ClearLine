#define MyAppName "ClearLine"
#define MyAppVersion "0.1.0"
#define MyAppPublisher "ClearLine"
#define MyAppExeName "ClearLine.exe"
#define MyHelperExeName "clearline-installer-helper.exe"

[Setup]
AppId={{7B7B0D7D-5B47-45D4-9C54-C2C4D6B9D7E1}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={autopf}\ClearLine
DefaultGroupName=ClearLine
DisableProgramGroupPage=yes
OutputDir=..\artifacts\installer
OutputBaseFilename=ClearLineSetup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
RestartApplications=no
UninstallDisplayIcon={app}\{#MyAppExeName}
SetupLogging=yes

[Languages]
Name: "chinesesimp"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "创建桌面快捷方式"; GroupDescription: "附加任务："; Flags: unchecked

[Files]
Source: "..\dist\ClearLine.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\models\deepfilternet\*"; DestDir: "{app}\models\deepfilternet"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\clearline-driver\artifacts\package\*"; DestDir: "{app}\driver\package"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\target\release\clearline-installer-helper.exe"; DestDir: "{app}\installer"; Flags: ignoreversion

[Icons]
Name: "{group}\ClearLine"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"
Name: "{group}\卸载 ClearLine"; Filename: "{uninstallexe}"
Name: "{autodesktop}\ClearLine"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\installer\{#MyHelperExeName}"; Parameters: "install-driver --package ""{app}\driver\package"""; StatusMsg: "正在安装 ClearLine Virtual Microphone 驱动..."; Flags: runhidden waituntilterminated
Filename: "{app}\installer\{#MyHelperExeName}"; Parameters: "verify-install --app ""{app}"" --require-device"; StatusMsg: "正在验证 ClearLine 安装..."; Flags: runhidden waituntilterminated
Filename: "{app}\{#MyAppExeName}"; Description: "启动 ClearLine"; Flags: nowait postinstall skipifsilent
Filename: "ms-settings:sound"; Description: "打开 Windows 声音设置"; Flags: shellexec postinstall skipifsilent unchecked

[UninstallRun]
Filename: "{app}\installer\{#MyHelperExeName}"; Parameters: "uninstall-driver"; RunOnceId: "ClearLineVirtualMicrophoneUninstall"; Flags: runhidden waituntilterminated

[Messages]
WelcomeLabel1=欢迎安装 ClearLine
WelcomeLabel2=安装程序将安装 ClearLine 主程序、DeepFilterNet 模型和 ClearLine Virtual Microphone 虚拟麦克风驱动。
FinishedHeadingLabel=ClearLine 安装完成
FinishedLabel=ClearLine 已安装。语音软件中请选择 ClearLine Virtual Microphone 作为录音设备。
