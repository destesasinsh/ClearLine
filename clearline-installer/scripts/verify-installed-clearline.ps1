param(
    [string]$AppDir,
    [switch]$SkipDevice
)

$ErrorActionPreference = "Stop"

function Assert-File {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { throw "Required installed file missing: $Path" }
}

function Assert-Directory {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path -PathType Container)) { throw "Required installed directory missing: $Path" }
}

function Get-ClearLineUninstallEntries {
    $roots = @(
        "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*",
        "HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*",
        "HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*"
    )
    foreach ($root in $roots) {
        Get-ItemProperty -Path $root -ErrorAction SilentlyContinue |
            Where-Object { $_.DisplayName -eq "ClearLine" -and $_.UninstallString }
    }
}

function Assert-ClearLineDevicePresent {
    $devices = @(Get-PnpDevice -ErrorAction SilentlyContinue | Where-Object {
        $_.FriendlyName -like "*ClearLine Virtual Microphone*" -or $_.InstanceId -like "ROOT\CLEARLINEVIRTUALAUDIO*"
    })
    if ($devices.Count -eq 0) {
        throw "ClearLine Virtual Microphone PnP device was not found."
    }
    foreach ($device in $devices) {
        Write-Host "Device: $($device.FriendlyName) [$($device.Status)] $($device.InstanceId)"
    }
}

if (-not $AppDir) {
    $AppDir = Join-Path $env:ProgramFiles "ClearLine"
}

Assert-Directory $AppDir
Assert-File (Join-Path $AppDir "ClearLine.exe")
Assert-File (Join-Path $AppDir "installer\clearline-installer-helper.exe")

foreach ($name in @("enc.onnx", "erb_dec.onnx", "df_dec.onnx", "config.ini")) {
    Assert-File (Join-Path $AppDir "models\deepfilternet\$name")
}
foreach ($name in @("ClearLineVirtualAudio.inf", "TabletAudioSample.sys", "KeywordDetectorContosoAdapter.dll", "clearline.cat")) {
    Assert-File (Join-Path $AppDir "driver\package\$name")
}

$helper = Join-Path $AppDir "installer\clearline-installer-helper.exe"
$helperArgs = @("verify-install", "--app", $AppDir)
if (-not $SkipDevice) { $helperArgs += "--require-device" }
Write-Host "Running helper verification: $helper verify-install --app `"$AppDir`"$(@{ $true=' --require-device'; $false='' }[-not $SkipDevice])"
& $helper @helperArgs
if ($LASTEXITCODE -ne 0) { throw "clearline-installer-helper verify-install failed with exit code $LASTEXITCODE" }

$entries = @(Get-ClearLineUninstallEntries)
if ($entries.Count -eq 0) {
    throw "ClearLine uninstall registry entry was not found."
}
foreach ($entry in $entries) {
    Write-Host "UninstallString: $($entry.UninstallString)"
}

$shortcut = Join-Path $env:ProgramData "Microsoft\Windows\Start Menu\Programs\ClearLine\ClearLine.url"
Assert-File $shortcut

if (-not $SkipDevice) {
    Assert-ClearLineDevicePresent
}

Write-Host "ClearLine installed verification OK: $AppDir"
