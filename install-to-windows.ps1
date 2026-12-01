#Requires -Version 5.1
<#
.SYNOPSIS
  Install patched WezTerm-Thai binaries + ConPTY 1.22 into C:\Program Files\WezTerm
#>
param(
    [string]$TargetDir = "C:\Program Files\WezTerm"
)

$ErrorActionPreference = "Stop"

# Auto-elevate to Administrator if needed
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

$distDir = Join-Path $PSScriptRoot "dist"
if (-not (Test-Path (Join-Path $distDir "wezterm-gui.exe"))) {
    throw "dist\wezterm-gui.exe not found in $distDir"
}

$files = @(
    "wezterm-gui.exe",
    "wezterm.exe",
    "wezterm-mux-server.exe",
    "strip-ansi-escapes.exe",
    "conpty.dll",
    "OpenConsole.exe",
    "libEGL.dll",
    "libGLESv2.dll"
)

# Stop running WezTerm processes so files aren't locked
$running = Get-Process -Name "wezterm-gui", "wezterm-mux-server", "wezterm" -ErrorAction SilentlyContinue
if ($running) {
    Write-Host "Closing running WezTerm processes..." -ForegroundColor Cyan
    $running | Stop-Process -Force
    Start-Sleep -Milliseconds 800
}

if (-not (Test-Path $TargetDir)) {
    New-Item -ItemType Directory -Force -Path $TargetDir | Out-Null
}

# Backup existing binaries once before replacing
$backupDir = Join-Path $TargetDir "backup-original"
if (-not (Test-Path $backupDir)) {
    New-Item -ItemType Directory -Force -Path $backupDir | Out-Null
    foreach ($f in $files) {
        $existing = Join-Path $TargetDir $f
        if (Test-Path $existing) {
            Copy-Item $existing -Destination $backupDir -Force
        }
    }
    Write-Host "Backed up original files to: $backupDir" -ForegroundColor DarkGray
}

foreach ($f in $files) {
    $src = Join-Path $distDir $f
    if (Test-Path $src) {
        Copy-Item $src -Destination (Join-Path $TargetDir $f) -Force
        Write-Host "Installed: $f" -ForegroundColor Green
    }
}

Write-Host ""
Write-Host "Verification:" -ForegroundColor Cyan
& (Join-Path $TargetDir "wezterm-gui.exe") --version
Write-Host ""
Write-Host "WezTerm-Thai installed successfully to $TargetDir!" -ForegroundColor Green
Read-Host "Press Enter to close"
