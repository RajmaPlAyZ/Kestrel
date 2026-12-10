# Kestrel Uninstaller Script
# Run with: powershell -ExecutionPolicy Bypass -File Uninstall.ps1

$ErrorActionPreference = "Stop"

Write-Host "Kestrel Uninstaller" -ForegroundColor Cyan
Write-Host "==================`n" -ForegroundColor Cyan

# Check possible installation paths
$systemPath = "C:\Program Files\Kestrel"
$userPath = "$env:LOCALAPPDATA\Programs\Kestrel"

$installPath = $null
if (Test-Path $systemPath) {
    $installPath = $systemPath
} elseif (Test-Path $userPath) {
    $installPath = $userPath
} else {
    Write-Host "Kestrel installation not found." -ForegroundColor Yellow
    pause
    exit
}

Write-Host "Found Kestrel installation at: $installPath" -ForegroundColor Green
$confirm = Read-Host "`nAre you sure you want to uninstall Kestrel? (y/N)"

if ($confirm -ne 'y' -and $confirm -ne 'Y') {
    Write-Host "Uninstallation cancelled." -ForegroundColor Yellow
    pause
    exit
}

# Close any running Kestrel processes
Write-Host "`nChecking for running Kestrel processes..." -ForegroundColor Gray
$processes = Get-Process -Name "Kestrel" -ErrorAction SilentlyContinue
if ($processes) {
    Write-Host "Stopping Kestrel processes..." -ForegroundColor Yellow
    $processes | Stop-Process -Force
    Start-Sleep -Milliseconds 500
}

# Remove Start Menu shortcuts
Write-Host "Removing Start Menu shortcuts..." -ForegroundColor Gray
Remove-Item "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\Kestrel.lnk" -ErrorAction SilentlyContinue
Remove-Item "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Kestrel.lnk" -ErrorAction SilentlyContinue

# Remove desktop shortcut
Write-Host "Removing desktop shortcuts..." -ForegroundColor Gray
Remove-Item "$env:USERPROFILE\Desktop\Kestrel.lnk" -ErrorAction SilentlyContinue
Remove-Item "$env:PUBLIC\Desktop\Kestrel.lnk" -ErrorAction SilentlyContinue

# Remove installation directory
Write-Host "Removing installation directory..." -ForegroundColor Gray
Remove-Item $installPath -Recurse -Force

# Remove registry keys (if any)
Write-Host "Cleaning up registry..." -ForegroundColor Gray
Remove-Item "HKCU:\Software\Kestrel" -Recurse -ErrorAction SilentlyContinue

Write-Host "`n✓ Uninstallation complete!" -ForegroundColor Green
Write-Host "Kestrel has been removed from your system.`n" -ForegroundColor Cyan

pause
