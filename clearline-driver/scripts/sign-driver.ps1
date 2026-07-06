param(
    [string]$PackagePath = (Join-Path (Resolve-Path (Join-Path $PSScriptRoot "..")) "artifacts\package"),
    [string]$Subject = "CN=ClearLine Driver Test Certificate"
)

$ErrorActionPreference = "Stop"
$envInfo = (& (Join-Path $PSScriptRoot "check-driver-env.ps1") -Json | ConvertFrom-Json).Environment
$signtool = $envInfo.Signtool
if (-not $signtool) { throw "signtool.exe not found. Install Windows SDK/WDK." }

$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = [Security.Principal.WindowsPrincipal]::new($identity)
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw "Run this script in an elevated PowerShell window so the test certificate can be trusted locally."
}

$cert = Get-ChildItem Cert:\LocalMachine\My | Where-Object Subject -eq $Subject | Select-Object -First 1
if (-not $cert) {
    $cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject $Subject -CertStoreLocation Cert:\LocalMachine\My -KeyUsage DigitalSignature -KeyLength 2048 -HashAlgorithm SHA256
}

foreach ($storeName in @("Root", "TrustedPublisher")) {
    $store = New-Object System.Security.Cryptography.X509Certificates.X509Store($storeName, "LocalMachine")
    $store.Open("ReadWrite")
    try { $store.Add($cert) } finally { $store.Close() }
}

$cats = Get-ChildItem -LiteralPath $PackagePath -Filter "*.cat" -File -ErrorAction Stop
if ($cats.Count -eq 0) { throw "No .cat files found under $PackagePath" }
foreach ($cat in $cats) {
    & $signtool sign /v /fd SHA256 /s My /n $Subject $cat.FullName
    if ($LASTEXITCODE -ne 0) { throw "signtool failed for $($cat.FullName)" }
}
Write-Host "Signed $($cats.Count) catalog file(s)."
