#Requires -Version 5.1
<#
.SYNOPSIS
  Uninstall the native Windows 11 "Open WezTerm" right-click context menu.
#>
param(
    [string]$TargetDir = "C:\Program Files\WezTerm"
)

$ErrorActionPreference = "Stop"

$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator
)
if (-not $isAdmin) {
    $pwsh = (Get-Process -Id $PID).Path
    Start-Process -FilePath $pwsh -Verb RunAs -ArgumentList @(
        "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$PSCommandPath`"", "-TargetDir", "`"$TargetDir`""
    )
    exit 0
}

Get-AppxPackage -Name "WezTerm.ThaiContextMenu" -ErrorAction SilentlyContinue | Remove-AppxPackage

$rootStore = New-Object System.Security.Cryptography.X509Certificates.X509Store("Root", "LocalMachine")
$rootStore.Open("ReadWrite")
$toRemove = $rootStore.Certificates | Where-Object { $_.Subject -eq "CN=WezTermThaiLocal" }
foreach ($c in $toRemove) {
    $rootStore.Remove($c)
}
$rootStore.Close()

Stop-Process -Name explorer -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 800
Remove-Item (Join-Path $TargetDir "wezterm_explorer_command_x64.dll") -Force -ErrorAction SilentlyContinue
Remove-Item (Join-Path $TargetDir "WezTermContextMenu.msix") -Force -ErrorAction SilentlyContinue
if (-not (Get-Process -Name explorer -ErrorAction SilentlyContinue)) {
    Start-Process explorer.exe
}

Write-Host "Uninstalled WezTerm Windows 11 context menu." -ForegroundColor Green
Read-Host "Press Enter to close"
