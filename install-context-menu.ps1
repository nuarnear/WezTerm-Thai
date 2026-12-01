#Requires -Version 5.1
<#
.SYNOPSIS
  Install native Windows 11 top-level "Open WezTerm" right-click context menu
  (Sparse MSIX + IExplorerCommand COM DLL, just like "Open with Code").
#>
param(
    [string]$TargetDir = "C:\Program Files\WezTerm"
)

$ErrorActionPreference = "Stop"

$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator
)
if (-not $isAdmin) {
    Write-Host "Requesting Administrator privileges (UAC)..." -ForegroundColor Yellow
    $pwsh = (Get-Process -Id $PID).Path
    Start-Process -FilePath $pwsh -Verb RunAs -ArgumentList @(
        "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$PSCommandPath`"", "-TargetDir", "`"$TargetDir`""
    )
    exit 0
}

$extDir = Join-Path $PSScriptRoot "shell-ext"
$dllSrc = Join-Path $extDir "wezterm_explorer_command_x64.dll"
$msixSrc = Join-Path $extDir "WezTermContextMenu.msix"
$cerSrc = Join-Path $extDir "WezTermThaiLocal.cer"

foreach ($p in @($dllSrc, $msixSrc, $cerSrc)) {
    if (-not (Test-Path $p)) { throw "Missing required file: $p" }
}
if (-not (Test-Path (Join-Path $TargetDir "wezterm-gui.exe"))) {
    throw "wezterm-gui.exe not found in $TargetDir"
}

# 1. Trust the local self-signed certificate in LocalMachine\Root so Windows allows the Sparse MSIX
$cert = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2($cerSrc)
$rootStore = New-Object System.Security.Cryptography.X509Certificates.X509Store("Root", "LocalMachine")
$rootStore.Open("ReadWrite")
$existingCert = $rootStore.Certificates | Where-Object { $_.Thumbprint -eq $cert.Thumbprint } | Select-Object -First 1
if (-not $existingCert) {
    $rootStore.Add($cert)
    Write-Host "Trusted local certificate in LocalMachine\Root ($($cert.Thumbprint))" -ForegroundColor Green
} else {
    Write-Host "Local certificate already trusted ($($cert.Thumbprint))" -ForegroundColor DarkGray
}
$rootStore.Close()

# 2. Remove previous registration if present
$prev = Get-AppxPackage -Name "WezTerm.ThaiContextMenu" -ErrorAction SilentlyContinue
if ($prev) {
    Write-Host "Removing previous WezTerm.ThaiContextMenu package..." -ForegroundColor Cyan
    $prev | Remove-AppxPackage
}

# 3. Copy shell extension DLL & MSIX into C:\Program Files\WezTerm
# (Stop dllhost/explorer lock only if target DLL is locked)
$dllDst = Join-Path $TargetDir "wezterm_explorer_command_x64.dll"
$msixDst = Join-Path $TargetDir "WezTermContextMenu.msix"
try {
    Copy-Item $dllSrc -Destination $dllDst -Force
} catch {
    Write-Host "DLL is in use by Explorer; restarting explorer.exe to replace it..." -ForegroundColor Yellow
    Stop-Process -Name explorer -Force -ErrorAction SilentlyContinue
    Start-Sleep -Seconds 1
    Copy-Item $dllSrc -Destination $dllDst -Force
    Start-Process explorer.exe
}
Copy-Item $msixSrc -Destination $msixDst -Force
Write-Host "Copied wezterm_explorer_command_x64.dll & WezTermContextMenu.msix to $TargetDir" -ForegroundColor Green

# 4. Register the Sparse MSIX package pointing to C:\Program Files\WezTerm
Add-AppxPackage -Path $msixDst -ExternalLocation $TargetDir
Write-Host "Registered Sparse MSIX package WezTerm.ThaiContextMenu!" -ForegroundColor Green

# 5. Restart Explorer so the new Windows 11 top-level menu appears immediately
Write-Host "Refreshing Windows Explorer..." -ForegroundColor Cyan
Stop-Process -Name explorer -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 800
if (-not (Get-Process -Name explorer -ErrorAction SilentlyContinue)) {
    Start-Process explorer.exe
}

Write-Host ""
Write-Host "Done! Right-click any folder or folder background -> 'Open WezTerm' is now on the Windows 11 menu!" -ForegroundColor Green
Read-Host "Press Enter to close"
