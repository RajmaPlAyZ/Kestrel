param([switch]$Release)
$ErrorActionPreference = 'Stop'
$workspace = Split-Path -Parent $PSScriptRoot
Set-Location $workspace
function Invoke-Checked([string]$Program, [string[]]$Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "Failed ($LASTEXITCODE): $Program $Arguments" }
}
Invoke-Checked cargo @('fmt', '--all', '--', '--check')
Invoke-Checked cargo @('clippy', '--locked', '--all-targets', '--', '-D', 'warnings')
Invoke-Checked cargo @('test', '--manifest-path', 'vendor/lru/Cargo.toml', '--locked')
$previousProfile = $env:USERPROFILE
$previousLocal = $env:LOCALAPPDATA
$previousCargo = $env:CARGO_HOME
$previousRustup = $env:RUSTUP_HOME
$env:CARGO_HOME = if ($previousCargo) { $previousCargo } else { Join-Path $previousProfile '.cargo' }
$env:RUSTUP_HOME = if ($previousRustup) { $previousRustup } else { Join-Path $previousProfile '.rustup' }
$env:USERPROFILE = Join-Path $workspace 'target/test-profile'
$env:LOCALAPPDATA = Join-Path $env:USERPROFILE 'Local'
try {
    Invoke-Checked cargo @('test', '--locked')
} finally {
    $env:USERPROFILE = $previousProfile
    $env:LOCALAPPDATA = $previousLocal
    $env:CARGO_HOME = $previousCargo
    $env:RUSTUP_HOME = $previousRustup
}
Invoke-Checked cargo @('audit', '--deny', 'unsound', '--deny', 'yanked')
Invoke-Checked cargo @('audit', '--file', 'herdr/Cargo.lock', '--deny', 'unsound', '--deny', 'yanked')
if ($Release) {
    Invoke-Checked cargo @('build', '--release', '--locked')
    Invoke-Checked python @('scripts/check-pe.py')
    $smoke = Start-Process -FilePath (Join-Path $workspace 'target/release/kestrel-native.exe') -ArgumentList '--runtime-smoke' -WindowStyle Hidden -Wait -PassThru -RedirectStandardOutput (Join-Path $workspace 'target/runtime-smoke.stdout.log') -RedirectStandardError (Join-Path $workspace 'target/runtime-smoke.stderr.log')
    if ($smoke.ExitCode -ne 0) { throw "Runtime smoke failed ($($smoke.ExitCode)); see target/runtime-smoke.stderr.log" }
    Get-FileHash -Algorithm SHA256 target/release/kestrel-native.exe,herdr/target/x86_64-pc-windows-msvc/release/herdr.exe
}
