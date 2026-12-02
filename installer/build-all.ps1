# Збирає три варіанти програми та інсталятори до них у папку release\.
#   powershell -ExecutionPolicy Bypass -File installer\build-all.ps1 [-Only NVIDIA,AMD,Universal] [-SkipBuild]
#
# Збірка «чиста»: залежності лежать у нейтральній папці збирання, а шляхи до вихідних файлів
# у exe переписуються — у програмі не лишається шляхів і імені користувача машини, на якій її зібрали.
param([string[]]$Only = @("NVIDIA", "AMD", "Universal"), [switch]$SkipBuild)
$ErrorActionPreference = "Stop"
$Only = $Only | ForEach-Object { $_ -split "," } | ForEach-Object { $_.Trim() } | Where-Object { $_ }  # -File передає "A,B" одним рядком
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

# змінні середовища могли з'явитися після запуску оболонки (CUDA/Vulkan щойно встановлені)
foreach ($scope in "Machine", "User") {
    [Environment]::GetEnvironmentVariables($scope).GetEnumerator() |
        Where-Object { $_.Key -like "CUDA*" -or $_.Key -eq "VULKAN_SDK" } |
        ForEach-Object { Set-Item "env:$($_.Key)" $_.Value }
}
$env:Path = [Environment]::GetEnvironmentVariable("Path", "Machine") + ";" + [Environment]::GetEnvironmentVariable("Path", "User")
if (-not $env:LIBCLANG_PATH) { $env:LIBCLANG_PATH = "C:\Program Files\LLVM\bin" }

# Ninja замість MSBuild: MSBuild створює глибокі .tlog-шляхи, і підзбірка шейдерів Vulkan
# перевищує ліміт 260 символів. Ninja є у складі VS Build Tools, але потребує середовища vcvars64.
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
cmd /c "`"$vs\VC\Auxiliary\Build\vcvars64.bat`" >nul && set" | ForEach-Object {
    if ($_ -match "^([^=]+)=(.*)$") { Set-Item "env:$($Matches[1])" $Matches[2] }
}
$env:Path = "$vs\Common7\IDE\CommonExtensions\Microsoft\CMake\Ninja;" + $env:Path
$env:CMAKE_GENERATOR = "Ninja"
# CUDA-ядра для поширених поколінь: GTX 16/RTX 20 (75), RTX 30 (86), RTX 40 (89), RTX 50 (120)
$env:CUDAARCHS = "75;86;89;120"

# короткі шляхи збирання: вкладені CMake-підзбірки (шейдери Vulkan) упираються в ліміт 260 символів
$buildRoot = (Split-Path $root -Qualifier) + "\vb"
$env:CARGO_HOME = "$buildRoot\ch"   # залежності не в профілі користувача
$env:RUSTFLAGS = "--remap-path-prefix=$env:CARGO_HOME\registry\src=crates --remap-path-prefix=$root=voice-input " +
                 "--remap-path-prefix=$buildRoot=build --remap-path-prefix=$env:USERPROFILE=~"
# __FILE__ у C/C++/CUDA: обрізати префікс папки збирання
$env:CFLAGS = "/d1trimfile:$buildRoot\"
$env:CXXFLAGS = "/d1trimfile:$buildRoot\"
$env:CUDAFLAGS = "-Xcompiler=/d1trimfile:$buildRoot\"
$variants = @{
    NVIDIA    = @{ Args = @("--features", "cuda"); Dir = "$buildRoot\c" }
    AMD       = @{ Args = @("--no-default-features", "--features", "vulkan"); Dir = "$buildRoot\v" }
    Universal = @{ Args = @("--no-default-features"); Dir = "$buildRoot\u" }
}

# модель Whisper (кладеться в інсталятор)
$model = "$root\models\ggml-large-v3-turbo-q5_0.bin"
if (-not (Test-Path $model)) {
    New-Item -ItemType Directory -Force (Split-Path $model) | Out-Null
    Write-Host "== завантажую модель Whisper (~550 МБ)" -ForegroundColor Cyan
    Invoke-WebRequest "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin" -OutFile $model
}
$crt = Join-Path $env:VCToolsRedistDir "x64\Microsoft.VC143.CRT"
if (-not (Test-Path "$crt\vcruntime140.dll")) { throw "не знайдено Visual C++ Runtime у $crt" }

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$iscc = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe") |
    Where-Object { Test-Path $_ } | Select-Object -First 1

cargo run -q --no-default-features --target-dir $variants.Universal.Dir --example icons -- installer
if ($LASTEXITCODE) { throw "іконки не згенерувались" }
New-Item -ItemType Directory -Force release | Out-Null

foreach ($v in $Only) {
    $c = $variants[$v]
    if (-not $SkipBuild) {
        Write-Host "== $v : cargo build" -ForegroundColor Cyan
        cargo build --release @($c.Args) --target-dir $c.Dir
        if ($LASTEXITCODE) { throw "збірка $v не вдалася" }
    }
    Write-Host "== $v : інсталятор" -ForegroundColor Cyan
    & $iscc /Q "/DVariant=$v" "/DVersion=$version" "/DExeDir=$($c.Dir)\release" "/DModelFile=$model" "/DCrtDir=$crt" installer\voice-input.iss
    if ($LASTEXITCODE) { throw "інсталятор $v не вдався" }
}
Get-ChildItem release\*.exe | Format-Table Name, @{n = "MB"; e = { [int]($_.Length / 1MB) } }
