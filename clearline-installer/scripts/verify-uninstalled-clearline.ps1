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

Write-Host "ClearLine uninstall verification OK: $AppDir"
