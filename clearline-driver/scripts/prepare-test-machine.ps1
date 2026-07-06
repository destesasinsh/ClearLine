param(
    [ValidateSet("prepare", "install", "status")]
    [string]$Action = "prepare",
    [switch]$NoElevate
)

$ErrorActionPreference = "Stop"

function Test-IsAdmin {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = [Security.Principal.WindowsPrincipal]::new($identity)
    return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Invoke-ElevatedSelf {
    param([string]$Action)
    if ($NoElevate) { throw "Run this script from an elevated PowerShell window." }
    $script = $MyInvocation.MyCommand.Path
    $argList = @(
        "-NoProfile",
        "-ExecutionPolicy", "Bypass",
        "-File", "`"$script`"",
        "-Action", $Action,
        "-NoElevate"
    ) -join " "
    Write-Host "Requesting elevation for ClearLine driver test-machine preparation..."
    $proc = Start-Process -FilePath "powershell.exe" -ArgumentList $argList -Verb RunAs -Wait -PassThru
    exit $proc.ExitCode
}

function Get-TestSigningStatus {
    $bcd = & bcdedit /enum 2>$null | Out-String
    if ($bcd -match "testsigning\s+Yes|testsigning\s+on|testsigning\s+true") { return "On" }
    if ($bcd -match "testsigning") { return "Off" }
    return "Off"
}

function Show-Status {
    & (Join-Path $PSScriptRoot "check-vs-driverkit.ps1")
    & (Join-Path $PSScriptRoot "verify-build-ready.ps1")
    & (Join-Path $PSScriptRoot "verify-driver-package.ps1")
    Write-Host "TESTSIGNING: $(Get-TestSigningStatus)"
    & (Join-Path $PSScriptRoot "check-device.ps1")
}

if ($Action -eq "status") {
    Show-Status
    exit 0
}

if (-not (Test-IsAdmin)) {
    Invoke-ElevatedSelf -Action $Action
}

$testSigning = Get-TestSigningStatus
if ($testSigning -ne "On") {
    Write-Host "TESTSIGNING is Off. Enabling it now..."
    & bcdedit /set TESTSIGNING ON
    if ($LASTEXITCODE -ne 0) { throw "bcdedit /set TESTSIGNING ON failed with exit code $LASTEXITCODE" }
    Write-Host "TESTSIGNING has been enabled in the boot configuration. Reboot Windows, then run:"
    Write-Host "powershell -NoProfile -ExecutionPolicy Bypass -File .\clearline-driver\scripts\prepare-test-machine.ps1 -Action install"
    exit 3
}

Write-Host "TESTSIGNING is On. Signing package in LocalMachine stores..."
& (Join-Path $PSScriptRoot "sign-driver.ps1") -NoElevate
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "Verifying signed package..."
& (Join-Path $PSScriptRoot "verify-driver-package.ps1") -RequireSignedCatalog -RequireMachineTrustedCatalog -RequireMachineTrustedBinaries
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

if ($Action -in @("prepare", "install")) {
    Write-Host "Installing ClearLine virtual audio driver..."
    & (Join-Path $PSScriptRoot "install-driver.ps1") -NoElevate
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    & (Join-Path $PSScriptRoot "check-device.ps1")
}
