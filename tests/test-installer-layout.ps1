$ErrorActionPreference = "Stop"

function Assert-FileExists {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path)) {
        throw "Missing installer file: $Path"
    }
}

function Assert-Contains {
    param(
        [string]$Text,
        [string]$Marker,
        [string]$Label
    )
    if ($Text -notlike "*$Marker*") {
        throw "$Label missing marker: $Marker"
    }
}

function Assert-NotContains {
    param(
        [string]$Text,
        [string]$Marker,
        [string]$Label
    )
    if ($Text -like "*$Marker*") {
        throw "$Label should not contain marker: $Marker"
    }
}

$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$InstallerRoot = Join-Path $RepoRoot "clearline-installer"
$HelperRoot = Join-Path $RepoRoot "clearline-installer-helper"
$IssPath = Join-Path $InstallerRoot "ClearLine.iss"
$BuildScript = Join-Path $InstallerRoot "scripts\build-installer.ps1"
$ArtifactVerifier = Join-Path $InstallerRoot "scripts\verify-installer-artifact.ps1"
$HelperCargo = Join-Path $HelperRoot "Cargo.toml"
$HelperMain = Join-Path $HelperRoot "src\main.rs"

foreach ($path in @($IssPath, $BuildScript, $ArtifactVerifier, $HelperCargo, $HelperMain)) {
    Assert-FileExists -Path $path
}

$iss = Get-Content -LiteralPath $IssPath -Raw
foreach ($marker in @(
    "PrivilegesRequired=admin",
    "DefaultDirName={autopf}\ClearLine",
    'Source: "..\dist\ClearLine.exe"',
    'Source: "..\dist\models\deepfilternet\*"',
    'Source: "..\clearline-driver\artifacts\package\*"',
    'Source: "..\target\release\clearline-installer-helper.exe"',
    "clearline-installer-helper.exe",
    "install-driver --package",
    "uninstall-driver",
    "verify-install --app",
    "ClearLine Virtual Microphone"
)) {
    Assert-Contains -Text $iss -Marker $marker -Label "ClearLine.iss"
}
foreach ($marker in @("powershell.exe", "install-driver.ps1", "uninstall-driver.ps1", "verify-install.ps1", 'Source: "..\clearline-driver\scripts\*"')) {
    Assert-NotContains -Text $iss -Marker $marker -Label "ClearLine.iss"
}

$build = Get-Content -LiteralPath $BuildScript -Raw
foreach ($marker in @(
    "cargo build -p clearline-installer-helper --release",
    "SkipCompile",
    "ISCC.exe",
    "Get-Command",
    "Registry::HKEY_LOCAL_MACHINE",
    "Registry::HKEY_CURRENT_USER",
    "winget install --id JRSoftware.InnoSetup -e",
    "ClearLine.exe",
    "enc.onnx",
    "ClearLineVirtualAudio.inf",
    "clearline-installer-helper.exe"
)) {
    Assert-Contains -Text $build -Marker $marker -Label "build-installer.ps1"
}


$artifactVerifierText = Get-Content -LiteralPath $ArtifactVerifier -Raw
foreach ($marker in @(
    "ClearLineSetup.exe",
    "Get-FileHash",
    "Get-AuthenticodeSignature",
    "Length",
    "SHA256"
)) {
    Assert-Contains -Text $artifactVerifierText -Marker $marker -Label "verify-installer-artifact.ps1"
}

$helper = Get-Content -LiteralPath $HelperMain -Raw
foreach ($marker in @(
    "install-driver",
    "uninstall-driver",
    "verify-install",
    "SetupDiCreateDeviceInfoList",
    "SetupDiCreateDeviceInfoW",
    "SetupDiSetDeviceRegistryPropertyW",
    "SetupDiCallClassInstaller",
    "UpdateDriverForPlugAndPlayDevicesW",
    "pnputil"
)) {
    Assert-Contains -Text $helper -Marker $marker -Label "clearline-installer-helper"
}
Assert-NotContains -Text $helper -Marker "powershell" -Label "clearline-installer-helper"

Write-Host "ClearLine installer native-helper layout OK"
