param(
    [switch]$SkipCompile,
    [string]$ISCCPath
)

$ErrorActionPreference = "Stop"

function Assert-File {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { throw "Required file missing: $Path" }
}

function Find-ISCC {
    param([string]$PreferredPath)
    $candidates = @()
    if ($PreferredPath) { $candidates += $PreferredPath }
    if ($env:INNO_SETUP_ISCC) { $candidates += $env:INNO_SETUP_ISCC }
    $candidates += @(
        (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"),
        (Join-Path $env:ProgramFiles "Inno Setup 6\ISCC.exe"),
        (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 5\ISCC.exe"),
        (Join-Path $env:ProgramFiles "Inno Setup 5\ISCC.exe")
    )
    foreach ($candidate in $candidates | Where-Object { $_ }) {
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { return (Resolve-Path -LiteralPath $candidate).Path }
    }
    throw "ISCC.exe not found. Install Inno Setup 6 or set INNO_SETUP_ISCC to the full ISCC.exe path."
}

$ScriptRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$InstallerRoot = Resolve-Path (Join-Path $ScriptRoot "..")
$RepoRoot = Resolve-Path (Join-Path $InstallerRoot "..")
$IssPath = Join-Path $InstallerRoot "ClearLine.iss"
$OutputDir = Join-Path $RepoRoot "artifacts\installer"
$HelperExe = Join-Path $RepoRoot "target\release\clearline-installer-helper.exe"

Push-Location $RepoRoot
try {
    $helperBuildCommand = "cargo build -p clearline-installer-helper --release"
    Write-Host $helperBuildCommand
    & cargo build -p clearline-installer-helper --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build for clearline-installer-helper failed with exit code $LASTEXITCODE" }
} finally {
    Pop-Location
}

Assert-File (Join-Path $RepoRoot "dist\ClearLine.exe")
foreach ($name in @("enc.onnx", "erb_dec.onnx", "df_dec.onnx", "config.ini")) {
    Assert-File (Join-Path $RepoRoot "dist\models\deepfilternet\$name")
}
foreach ($name in @("ClearLineVirtualAudio.inf", "TabletAudioSample.sys", "KeywordDetectorContosoAdapter.dll", "clearline.cat")) {
    Assert-File (Join-Path $RepoRoot "clearline-driver\artifacts\package\$name")
}
Assert-File $HelperExe
Assert-File $IssPath

New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null
Write-Host "ClearLine installer payload validation passed."
Write-Host "OutputDir: $OutputDir"

if ($SkipCompile) {
    Write-Host "SkipCompile is set; not invoking ISCC.exe."
    exit 0
}

$iscc = Find-ISCC -PreferredPath $ISCCPath
Write-Host "Using ISCC.exe: $iscc"
Push-Location $InstallerRoot
try {
    & $iscc $IssPath
    if ($LASTEXITCODE -ne 0) { throw "ISCC.exe failed with exit code $LASTEXITCODE" }
} finally {
    Pop-Location
}

$setup = Join-Path $OutputDir "ClearLineSetup.exe"
Assert-File $setup
Write-Host "ClearLine installer built: $setup"
