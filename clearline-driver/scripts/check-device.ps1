param(
    [string]$HardwareId = "Root\ClearLineVirtualAudio"
)

$ErrorActionPreference = "Stop"
Write-Host "PnP devices matching ClearLine:"
$devices = Get-PnpDevice -ErrorAction SilentlyContinue | Where-Object {
    $_.InstanceId -like "ROOT\CLEARLINEVIRTUALAUDIO*" -or
    $_.InstanceId -like "$HardwareId*" -or
    $_.FriendlyName -like "*ClearLine*"
}
if ($devices) {
    $devices | Format-Table -AutoSize Status, Class, FriendlyName, InstanceId
} else {
    Write-Host "<none>"
}

Write-Host ""
Write-Host "Audio capture endpoints containing ClearLine:"
try {
    Get-CimInstance Win32_SoundDevice | Where-Object { $_.Name -like "*ClearLine*" -or $_.PNPDeviceID -like "ROOT\\CLEARLINEVIRTUALAUDIO*" } | Format-Table -AutoSize Name, Status, PNPDeviceID
} catch {
    Write-Host "Win32_SoundDevice query failed: $($_.Exception.Message)"
}
