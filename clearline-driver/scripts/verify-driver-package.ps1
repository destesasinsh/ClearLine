param(
    [string]$PackagePath = (Join-Path (Resolve-Path (Join-Path $PSScriptRoot "..")) "artifacts\package"),
    [switch]$Json,
    [switch]$RequireSignedCatalog
)

$ErrorActionPreference = "Stop"

$packageExists = Test-Path -LiteralPath $PackagePath
$missing = @()
$warnings = @()
$files = @{}

if ($packageExists) {
    $package = Resolve-Path -LiteralPath $PackagePath
    foreach ($name in @("ClearLineVirtualAudio.inf", "TabletAudioSample.sys")) {
        $path = Join-Path $package $name
        if (Test-Path -LiteralPath $path) { $files[$name] = (Resolve-Path -LiteralPath $path).Path } else { $missing += $name }
    }
    $cats = @(Get-ChildItem -LiteralPath $package -Filter "*.cat" -File -ErrorAction SilentlyContinue)
    if ($cats.Count -eq 0) { $missing += "*.cat" }
    else { $files["Catalogs"] = @($cats | Select-Object -ExpandProperty FullName) }

    $infPath = Join-Path $package "ClearLineVirtualAudio.inf"
    if (Test-Path -LiteralPath $infPath) {
        $inf = Get-Content -LiteralPath $infPath -Raw -Encoding Unicode
        foreach ($marker in @("Root\ClearLineVirtualAudio", "ClearLine Virtual Microphone", "TabletAudioSample.sys")) {
            if ($inf -notlike "*$marker*") { $missing += "INF marker: $marker" }
        }
    }

    $catSignatures = @()
    foreach ($cat in $cats) {
        $sig = Get-AuthenticodeSignature -FilePath $cat.FullName
        $catSignatures += [pscustomobject]@{
            Path = $cat.FullName
            Status = [string]$sig.Status
            StatusMessage = [string]$sig.StatusMessage
            Signer = if ($sig.SignerCertificate) { $sig.SignerCertificate.Subject } else { $null }
        }
        if ($RequireSignedCatalog -and $sig.Status -ne "Valid") {
            $missing += "valid catalog signature: $($cat.Name)"
        } elseif ($sig.Status -ne "Valid") {
            $warnings += "Catalog is not valid-signed yet: $($cat.Name) ($($sig.Status))"
        }
    }
} else {
    $missing += "package directory: $PackagePath"
}

$ok = ($missing.Count -eq 0)
$result = [pscustomobject]@{
    PackageReady = $ok
    PackagePath = $PackagePath
    Files = $files
    Missing = $missing
    Warnings = $warnings
}
if ($packageExists) { $result | Add-Member -NotePropertyName CatalogSignatures -NotePropertyValue $catSignatures }

if ($Json) {
    $result | ConvertTo-Json -Depth 6
} else {
    if ($ok) {
        Write-Host "ClearLine driver package: READY"
    } else {
        Write-Host "ClearLine driver package: NOT READY"
    }
    Write-Host "PackagePath: $PackagePath"
    if ($missing.Count -gt 0) {
        Write-Host "Missing:"
        $missing | ForEach-Object { Write-Host " - $_" }
    }
    if ($warnings.Count -gt 0) {
        Write-Host "Warnings:"
        $warnings | ForEach-Object { Write-Host " - $_" }
    }
}

if (-not $ok) { exit 2 }
