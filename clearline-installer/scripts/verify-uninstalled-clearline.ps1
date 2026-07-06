param(
    [string]$AppDir,
    [switch]$AllowResidualDirectory
)

$ErrorActionPreference = "Stop"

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

function Get-ClearLinePnpDevices {
    @(Get-PnpDevice -ErrorAction SilentlyContinue | Where-Object {
        $_.FriendlyName -like "*ClearLine Virtual Microphone*" -or $_.InstanceId -like "ROOT\CLEARLINEVIRTUALAUDIO*"
    })
}

if (-not $AppDir) {
    $AppDir = Join-Path $env:ProgramFiles "ClearLine"
}

$exe = Join-Path $AppDir "ClearLine.exe"
if (Test-Path -LiteralPath $exe -PathType Leaf) {
    throw "ClearLine.exe still exists after uninstall: $exe"
}

if ((Test-Path -LiteralPath $AppDir -PathType Container) -and -not $AllowResidualDirectory) {
    throw "ClearLine install directory still exists after uninstall: $AppDir"
}
if (Test-Path -LiteralPath $AppDir -PathType Container) {
    Write-Warning "ClearLine install directory still exists, but AllowResidualDirectory was set: $AppDir"
}

$entries = @(Get-ClearLineUninstallEntries)
if ($entries.Count -gt 0) {
    foreach ($entry in $entries) { Write-Host "Residual UninstallString: $($entry.UninstallString)" }
    throw "ClearLine uninstall registry entry still exists."
}

$devices = @(Get-ClearLinePnpDevices)
if ($devices.Count -gt 0) {
    foreach ($device in $devices) {
        Write-Host "Residual device: $($device.FriendlyName) [$($device.Status)] $($device.InstanceId)"
    }
    throw "ClearLine Virtual Microphone PnP device still exists after uninstall."
}

Write-Host "ClearLine uninstall verification OK: $AppDir"
