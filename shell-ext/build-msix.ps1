$ErrorActionPreference = "Stop"
$sdk = "C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64"
$ext = $PSScriptRoot
$msix = Join-Path $ext "WezTermContextMenu.msix"
$dll = Join-Path $ext "wezterm_explorer_command_x64.dll"
$cer = Join-Path $ext "WezTermThaiLocal.cer"

& "$sdk\makeappx.exe" pack /d (Join-Path $ext "pkg") /p $msix /nv /o
if ($LASTEXITCODE -ne 0) { throw "makeappx failed" }

# Create or reuse self-signed code-signing cert in CurrentUser\My using .NET/PKI
$store = New-Object System.Security.Cryptography.X509Certificates.X509Store("My", "CurrentUser")
$store.Open("ReadWrite")
$cert = $store.Certificates | Where-Object { $_.Subject -eq "CN=WezTermThaiLocal" -and $_.HasPrivateKey } | Select-Object -First 1
$store.Close()

if (-not $cert) {
    $cert = New-SelfSignedCertificate `
        -Type Custom `
        -Subject "CN=WezTermThaiLocal" `
        -KeyUsage DigitalSignature `
        -FriendlyName "WezTermThaiLocal Context Menu" `
        -CertStoreLocation "Cert:\CurrentUser\My" `
        -TextExtension @("2.5.29.37={text}1.3.6.1.5.5.7.3.3", "2.5.29.19={text}") `
        -NotAfter (Get-Date).AddYears(10)
}

[System.IO.File]::WriteAllBytes($cer, $cert.Export([System.Security.Cryptography.X509Certificates.X509ContentType]::Cert))

& "$sdk\signtool.exe" sign /fd SHA256 /sha1 $cert.Thumbprint $msix
if ($LASTEXITCODE -ne 0) { throw "signtool msix failed" }
& "$sdk\signtool.exe" sign /fd SHA256 /sha1 $cert.Thumbprint $dll
if ($LASTEXITCODE -ne 0) { throw "signtool dll failed" }

Write-Host "Signed successfully! Thumbprint: $($cert.Thumbprint)" -ForegroundColor Green
