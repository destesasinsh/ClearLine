param(
    [string]$HardwareId = "Root\ClearLineVirtualAudio"
)

$ErrorActionPreference = "Stop"
Write-Host "PnP devices matching ClearLine:"
$devices = @(Get-PnpDevice -ErrorAction SilentlyContinue | Where-Object {
    $_.InstanceId -like "ROOT\CLEARLINEVIRTUALAUDIO*" -or
    $_.InstanceId -like "$HardwareId*" -or
    $_.FriendlyName -like "*ClearLine*"
})
if ($devices.Count -gt 0) {
    $devices | Format-Table -AutoSize Status, Class, FriendlyName, InstanceId
} else {
    Write-Host "<none>"
}

foreach ($device in $devices) {
    Write-Host ""
    Write-Host "Details for $($device.InstanceId):"
    $props = @(Get-PnpDeviceProperty -InstanceId $device.InstanceId -ErrorAction SilentlyContinue)
    foreach ($key in @(
        "DEVPKEY_Device_HardwareIds",
        "DEVPKEY_Device_Service",
        "DEVPKEY_Device_Driver",
        "DEVPKEY_Device_ProblemCode",
        "DEVPKEY_Device_DevNodeStatus",
        "DEVPKEY_Device_Stack"
    )) {
        $prop = $props | Where-Object KeyName -eq $key | Select-Object -First 1
        if ($prop) {
            $data = if ($prop.Data -is [array]) { $prop.Data -join "; " } else { $prop.Data }
            Write-Host "  $key = $data"
        } else {
            Write-Host "  $key = <missing>"
        }
    }
    Write-Host "  Device interfaces:"
    $interfaces = & pnputil /enum-interfaces /instanceid $device.InstanceId 2>$null | Out-String
    if ($interfaces -match "Instance ID|Interface") {
        $interfaces.Trim() -split "`r?`n" | Where-Object { $_ -match "Instance ID|Interface|Class GUID|Enabled|Disabled" } | ForEach-Object { Write-Host "    $_" }
    } else {
        Write-Host "    <none>"
    }
}

Write-Host ""
Write-Host "Audio capture endpoints containing ClearLine:"
try {
    Get-CimInstance Win32_SoundDevice | Where-Object { $_.Name -like "*ClearLine*" -or $_.PNPDeviceID -like "ROOT\\CLEARLINEVIRTUALAUDIO*" } | Format-Table -AutoSize Name, Status, PNPDeviceID
} catch {
    Write-Host "Win32_SoundDevice query failed: $($_.Exception.Message)"
}
