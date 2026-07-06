param(
    [string]$HardwareId = "Root\ClearLineVirtualAudio"
)

$ErrorActionPreference = "Stop"
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = [Security.Principal.WindowsPrincipal]::new($identity)
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw "Run this script from an elevated PowerShell window."
}

Write-Host "Removing devices matching $HardwareId"
& pnputil /remove-device /deviceid $HardwareId /subtree /force

Write-Host "Finding ClearLine driver packages in Driver Store"
$drivers = & pnputil /enum-drivers /class Media /files /ids | Out-String
$matches = [regex]::Matches($drivers, "Published Name\s*:\s*(oem\d+\.inf)(?s).*?ClearLineVirtualAudio|Published Name\s*:\s*(oem\d+\.inf)(?s).*?Root\\ClearLineVirtualAudio")
$names = @()
foreach ($m in $matches) {
    foreach ($g in $m.Groups) {
        if ($g.Value -match '^oem\d+\.inf$') { $names += $g.Value }
    }
}
$names = $names | Sort-Object -Unique
foreach ($name in $names) {
    Write-Host "Deleting driver package $name"
    & pnputil /delete-driver $name /uninstall /force
}
if ($names.Count -eq 0) {
    Write-Host "No ClearLine driver package found in Driver Store."
}
