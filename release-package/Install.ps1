# Kestrel Installer Script
# Run with: powershell -ExecutionPolicy Bypass -File Install.ps1

$ErrorActionPreference = "Stop"

Write-Host "Kestrel v1.0.0 Installer" -ForegroundColor Cyan
Write-Host "========================`n" -ForegroundColor Cyan

# Check if running as administrator
$isAdmin = ([Security.Principal.WindowsPrincipal] [Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)

if ($isAdmin) {
    $installPath = "C:\Program Files\Kestrel"
    Write-Host "Installing to: $installPath (system-wide)" -ForegroundColor Green
} else {
    $installPath = "$env:LOCALAPPDATA\Programs\Kestrel"
    Write-Host "Installing to: $installPath (current user)" -ForegroundColor Yellow
    Write-Host "Tip: Run as Administrator for system-wide installation`n" -ForegroundColor Gray
}

# Create installation directory
Write-Host "Creating installation directory..." -ForegroundColor Gray
New-Item -Path $installPath -ItemType Directory -Force | Out-Null

# Copy executable
Write-Host "Copying Kestrel.exe..." -ForegroundColor Gray
Copy-Item "Kestrel.exe" "$installPath\Kestrel.exe" -Force

# Create Start Menu shortcut
Write-Host "Creating Start Menu shortcut..." -ForegroundColor Gray
$startMenuPath = if ($isAdmin) {
    "$env:ProgramData\Microsoft\Windows\Start Menu\Programs"
} else {
    "$env:APPDATA\Microsoft\Windows\Start Menu\Programs"
}
$WScriptShell = New-Object -ComObject WScript.Shell
$shortcut = $WScriptShell.CreateShortcut("$startMenuPath\Kestrel.lnk")
$shortcut.TargetPath = "$installPath\Kestrel.exe"
$shortcut.Description = "Kestrel Native Preview"
$shortcut.WorkingDirectory = $installPath
$shortcut.Save()

# Ask about desktop shortcut
$createDesktop = Read-Host "`nCreate desktop shortcut? (Y/n)"
if ($createDesktop -ne 'n' -and $createDesktop -ne 'N') {
    Write-Host "Creating desktop shortcut..." -ForegroundColor Gray
    $desktopShortcut = $WScriptShell.CreateShortcut("$env:USERPROFILE\Desktop\Kestrel.lnk")
    $desktopShortcut.TargetPath = "$installPath\Kestrel.exe"
    $desktopShortcut.Description = "Kestrel Native Preview"
    $desktopShortcut.WorkingDirectory = $installPath
    $desktopShortcut.Save()
}

Write-Host "`n✓ Installation complete!" -ForegroundColor Green
Write-Host "`nKestrel has been installed to: $installPath" -ForegroundColor Cyan
Write-Host "You can now launch Kestrel from the Start Menu or desktop shortcut.`n" -ForegroundColor Cyan

pause
