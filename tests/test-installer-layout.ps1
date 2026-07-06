$ErrorActionPreference = "Stop"

function Assert-FileExists {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path)) {
        throw "Missing installer file: $Path"
    }
}

function Assert-FileMissing {
    param([string]$Path)
    if (Test-Path -LiteralPath $Path) {
        throw "Installer path should not exist in native setup mode: $Path"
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
$SetupRoot = Join-Path $RepoRoot "clearline-setup"
$LegacyIssPath = Join-Path $InstallerRoot "ClearLine.iss"
$BuildScript = Join-Path $InstallerRoot "scripts\build-installer.ps1"
$ArtifactVerifier = Join-Path $InstallerRoot "scripts\verify-installer-artifact.ps1"
$InstalledVerifier = Join-Path $InstallerRoot "scripts\verify-installed-clearline.ps1"
$UninstalledVerifier = Join-Path $InstallerRoot "scripts\verify-uninstalled-clearline.ps1"
$HelperCargo = Join-Path $HelperRoot "Cargo.toml"
$HelperMain = Join-Path $HelperRoot "src\main.rs"
$SetupCargo = Join-Path $SetupRoot "Cargo.toml"
$SetupBuild = Join-Path $SetupRoot "build.rs"
$SetupMain = Join-Path $SetupRoot "src\main.rs"
$SetupManifest = Join-Path $SetupRoot "ClearLineSetup.exe.manifest"

Assert-FileMissing -Path $LegacyIssPath
foreach ($path in @($BuildScript, $ArtifactVerifier, $InstalledVerifier, $UninstalledVerifier, $HelperCargo, $HelperMain, $SetupCargo, $SetupBuild, $SetupMain, $SetupManifest)) {
    Assert-FileExists -Path $path
}

$build = Get-Content -LiteralPath $BuildScript -Raw
foreach ($marker in @(
    "cargo build -p clearline-installer-helper --release",
    "cargo build -p clearline-setup --release",
    "CLEARLINE_SETUP_STRICT_PAYLOAD",
    "ClearLineSetup.exe",
    "clearline-setup.exe",
    "verify-installer-artifact.ps1",
    "SkipCompile"
)) {
    Assert-Contains -Text $build -Marker $marker -Label "build-installer.ps1"
}
foreach ($marker in @("ISCC.exe", "Inno Setup", "winget install --id JRSoftware.InnoSetup -e", "ClearLine.iss")) {
    Assert-NotContains -Text $build -Marker $marker -Label "build-installer.ps1"
}

$setupBuildText = Get-Content -LiteralPath $SetupBuild -Raw
foreach ($marker in @(
    "embed_manifest_file",
    "ClearLineSetup.exe.manifest",
    "include_bytes!",
    "ClearLine.exe",
    "dist",
    "models/deepfilternet",
    "ClearLineVirtualAudio.inf",
    "clearline-installer-helper.exe",
    "CLEARLINE_SETUP_STRICT_PAYLOAD"
)) {
    Assert-Contains -Text $setupBuildText -Marker $marker -Label "clearline-setup build.rs"
}


$setupManifestText = Get-Content -LiteralPath $SetupManifest -Raw
foreach ($marker in @(
    "requestedExecutionLevel",
    "requireAdministrator",
    "ClearLineSetup.exe",
    "ClearLine"
)) {
    Assert-Contains -Text $setupManifestText -Marker $marker -Label "ClearLineSetup.exe.manifest"
}

$setupMainText = Get-Content -LiteralPath $SetupMain -Raw
foreach ($marker in @(
    'windows_subsystem = "windows"',
    "CREATE_NO_WINDOW",
    "CommandExt",
    "SetupLog",
    "OpenOptions",
    "ProgramData",
    "ClearLineSetup-",
    "run_helper_logged",
    "stdout",
    "stderr",
    "ProgramFiles",
    "ShellExecuteExW",
    "SHELLEXECUTEINFOW",
    "SEE_MASK_NOCLOSEPROCESS",
    "WaitForSingleObject",
    "GetExitCodeProcess",
    "CloseHandle",
    "--cleanup-install-dir",
    "spawn_cleanup_copy",
    "cleanup_install_dir_with_retry",
    "ClearLineSetup-cleanup.exe",
    "remove_install_dir_now",
    "env::temp_dir",
    "Cleanup attempt",
    "ping -n 2 127.0.0.1 >nul",
    "runas",
    "clearline-installer-helper.exe",
    "install-driver",
    "verify-install",
    "uninstall-driver",
    "UninstallString",
    "ClearLine Virtual Microphone",
    "ClearLineSetup.exe"
)) {
    Assert-Contains -Text $setupMainText -Marker $marker -Label "clearline-setup main.rs"
}
Assert-NotContains -Text $setupMainText -Marker "powershell" -Label "clearline-setup main.rs"

$artifactVerifierText = Get-Content -LiteralPath $ArtifactVerifier -Raw
foreach ($marker in @(
    "ClearLineSetup.exe",
    "Get-FileHash",
    "Get-AuthenticodeSignature",
    "Length",
    "SHA256",
    "Subsystem",
    "requireAdministrator"
)) {
    Assert-Contains -Text $artifactVerifierText -Marker $marker -Label "verify-installer-artifact.ps1"
}

$installedVerifierText = Get-Content -LiteralPath $InstalledVerifier -Raw
foreach ($marker in @(
    "ClearLine.exe",
    "clearline-installer-helper.exe",
    "verify-install --app",
    "ClearLine Virtual Microphone",
    "Get-ItemProperty",
    "Get-PnpDevice"
)) {
    Assert-Contains -Text $installedVerifierText -Marker $marker -Label "verify-installed-clearline.ps1"
}

$uninstalledVerifierText = Get-Content -LiteralPath $UninstalledVerifier -Raw
foreach ($marker in @(
    "ClearLine.exe",
    "ClearLine Virtual Microphone",
    "Get-ItemProperty",
    "Get-PnpDevice",
    "UninstallString"
)) {
    Assert-Contains -Text $uninstalledVerifierText -Marker $marker -Label "verify-uninstalled-clearline.ps1"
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

Write-Host "ClearLine native self-contained installer layout OK"
