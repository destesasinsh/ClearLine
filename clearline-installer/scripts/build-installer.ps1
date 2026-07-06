param(
    [switch]$SkipCompile,
    [string]$ISCCPath
)

$ErrorActionPreference = "Stop"

function Assert-File {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { throw "Required file missing: $Path" }
}

function Test-ISCCCandidate {
    param([string]$Path)
    return ($Path -and (Test-Path -LiteralPath $Path -PathType Leaf))
}

function Add-ISCCCandidate {
    param(
        [System.Collections.Generic.List[string]]$Candidates,
        [string]$Path
    )
    if ($Path -and -not $Candidates.Contains($Path)) { $Candidates.Add($Path) | Out-Null }
}

function Add-ISCCRegistryCandidates {
    param([System.Collections.Generic.List[string]]$Candidates)
    $registryRoots = @(
        "Registry::HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*",
        "Registry::HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*",
        "Registry::HKEY_CURRENT_USER\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*"
    )
    foreach ($root in $registryRoots) {
        Get-ItemProperty -Path $root -ErrorAction SilentlyContinue |
            Where-Object { $_.DisplayName -like "Inno Setup*" -and $_.InstallLocation } |
            ForEach-Object { Add-ISCCCandidate -Candidates $Candidates -Path (Join-Path $_.InstallLocation "ISCC.exe") }
    }
}

function Find-ISCC {
    param([string]$PreferredPath)
    $candidates = [System.Collections.Generic.List[string]]::new()
    Add-ISCCCandidate -Candidates $candidates -Path $PreferredPath
    Add-ISCCCandidate -Candidates $candidates -Path $env:INNO_SETUP_ISCC

    $pathCommand = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($pathCommand) { Add-ISCCCandidate -Candidates $candidates -Path $pathCommand.Source }

    Add-ISCCCandidate -Candidates $candidates -Path (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe")
    Add-ISCCCandidate -Candidates $candidates -Path (Join-Path $env:ProgramFiles "Inno Setup 6\ISCC.exe")
    Add-ISCCCandidate -Candidates $candidates -Path (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 5\ISCC.exe")
    Add-ISCCCandidate -Candidates $candidates -Path (Join-Path $env:ProgramFiles "Inno Setup 5\ISCC.exe")
    Add-ISCCRegistryCandidates -Candidates $candidates

    foreach ($candidate in $candidates) {
        if (Test-ISCCCandidate -Path $candidate) { return (Resolve-Path -LiteralPath $candidate).Path }
    }

    $installHint = "winget install --id JRSoftware.InnoSetup -e"
    throw "ISCC.exe not found. Install Inno Setup 6, then rerun this script. Suggested command: $installHint. You can also set INNO_SETUP_ISCC or pass -ISCCPath to the full ISCC.exe path."
}

$ScriptRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$InstallerRoot = Resolve-Path (Join-Path $ScriptRoot "..")
$RepoRoot = Resolve-Path (Join-Path $InstallerRoot "..")
$IssPath = Join-Path $InstallerRoot "ClearLine.iss"
$OutputDir = Join-Path $RepoRoot "artifacts\installer"
$HelperExe = Join-Path $RepoRoot "target\release\clearline-installer-helper.exe"
$ArtifactVerifier = Join-Path $ScriptRoot "verify-installer-artifact.ps1"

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
Assert-File $ArtifactVerifier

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
& $ArtifactVerifier -InstallerPath $setup
if ($LASTEXITCODE -ne 0) { throw "Installer artifact verification failed with exit code $LASTEXITCODE" }
Write-Host "ClearLine installer built: $setup"
