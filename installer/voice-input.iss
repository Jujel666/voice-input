; Інсталятор «Голосовий ввід». Збирається скриптом build-all.ps1 (передає Variant / ExeDir / ModelFile / Version).
; Variant: NVIDIA (CUDA), AMD (Vulkan), Universal (CPU).

#ifndef Variant
  #define Variant "Universal"
#endif
#ifndef Version
  #define Version "1.0.1"
#endif
#ifndef ExeDir
  #define ExeDir "..\target\release"
#endif
#ifndef ModelFile
  #define ModelFile "..\models\ggml-large-v3-turbo-q5_0.bin"
#endif
#ifndef CudaBin
  #define CudaBin "C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v13.5\bin\x64"
#endif
#ifndef CrtDir
  #error CrtDir (папка Microsoft.VC143.CRT) передає build-all.ps1
#endif

#if Variant == "NVIDIA"
  #define VariantName "NVIDIA (CUDA)"
#elif Variant == "AMD"
  #define VariantName "AMD / Intel (Vulkan)"
#else
  #define VariantName "універсальна (CPU)"
#endif

[Setup]
; спільний AppId для всіх варіантів: встановлення іншого варіанта замінює попередній
AppId={{6B2F3C1E-8D4A-4F6B-9C2E-5A7D1E3B9F40}
AppName=Голосовий ввід
AppVersion={#Version}
AppVerName=Голосовий ввід {#Version} — {#VariantName}
AppPublisher=Voice Input
AppCopyright=Copyright (c) 2026 Voice Input developers
LicenseFile=EULA.txt
VersionInfoVersion={#Version}
VersionInfoCompany=Voice Input
VersionInfoDescription=Голосовий ввід — інсталятор
VersionInfoCopyright=Copyright (c) 2026 Voice Input developers
VersionInfoProductName=Голосовий ввід
VersionInfoProductVersion={#Version}
DefaultDirName={localappdata}\Programs\VoiceInput
DefaultGroupName=Голосовий ввід
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\release
OutputBaseFilename=VoiceInput-{#Version}-{#Variant}-Setup
SetupIconFile=app.ico
UninstallDisplayIcon={app}\voice-input.exe
; ultra64 з кількома потоками не влазить у пам'ять 32-бітного ISCC на ~1 ГБ (cuBLAS):
; max (словник 32 МБ), 2 потоки, стискання в окремому процесі
Compression=lzma2/max
SolidCompression=yes
LZMANumBlockThreads=2
LZMAUseSeparateProcess=yes
WizardStyle=modern
CloseApplications=no

[Languages]
Name: "uk"; MessagesFile: "compiler:Languages\Ukrainian.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "autostart"; Description: "Запускати разом із Windows"; GroupDescription: "Додатково:"
Name: "desktopicon"; Description: "Ярлик на робочому столі"; GroupDescription: "Додатково:"; Flags: unchecked

[Files]
Source: "{#ExeDir}\voice-input.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#ModelFile}"; DestDir: "{app}\models"; Flags: ignoreversion nocompression
Source: "README.txt"; DestDir: "{app}"; Flags: ignoreversion isreadme
Source: "EULA.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "PRIVACY.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
; Visual C++ Runtime поруч з exe (app-local): на чистій Windows його може не бути
Source: "{#CrtDir}\msvcp140.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#CrtDir}\vcruntime140.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#CrtDir}\vcruntime140_1.dll"; DestDir: "{app}"; Flags: ignoreversion
#if Variant == "NVIDIA"
Source: "{#CudaBin}\cublas64_13.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#CudaBin}\cublasLt64_13.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#CudaBin}\cudart64_13.dll"; DestDir: "{app}"; Flags: ignoreversion
#endif

[Icons]
Name: "{group}\Голосовий ввід"; Filename: "{app}\voice-input.exe"
Name: "{group}\Налаштування (папка)"; Filename: "{userappdata}\VoiceInput"
Name: "{group}\Видалити Голосовий ввід"; Filename: "{uninstallexe}"
Name: "{userdesktop}\Голосовий ввід"; Filename: "{app}\voice-input.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "VoiceInput"; \
  ValueData: """{app}\voice-input.exe"""; Tasks: autostart; Flags: uninsdeletevalue
; значення автозапуску могла створити сама програма (меню трея) — прибрати при видаленні
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueName: "VoiceInput"; Flags: dontcreatekey uninsdeletevalue

[Run]
Filename: "{app}\voice-input.exe"; Description: "Запустити Голосовий ввід"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\voice-input.log*"

[Code]
procedure StopApp();
var Code: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM voice-input.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopApp();   // оновлення поверх запущеної програми
  Result := '';
end;

function InitializeUninstall(): Boolean;
begin
  StopApp();
  Result := True;
end;
