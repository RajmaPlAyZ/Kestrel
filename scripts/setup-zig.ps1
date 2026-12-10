$ErrorActionPreference = 'Stop'
$workspace = Split-Path -Parent $PSScriptRoot
$cache = Join-Path $workspace 'target/toolchains'
$name = 'zig-x86_64-windows-0.16.0'
$archive = Join-Path $cache "$name.zip"
$checksum = '68659eb5f1e4eb1437a722f1dd889c5a322c9954607f5edcf337bc3684a75a7e'
New-Item -ItemType Directory -Force $cache | Out-Null
if (!(Test-Path -LiteralPath $archive)) {
    $partial = "$archive.partial"
    Invoke-WebRequest -Uri "https://ziglang.org/download/0.16.0/$name.zip" -OutFile $partial
    if ((Get-FileHash -LiteralPath $partial -Algorithm SHA256).Hash -ne $checksum) { throw 'Zig download checksum mismatch' }
    Move-Item -LiteralPath $partial -Destination $archive -Force
}
if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $checksum) { throw 'Cached Zig archive checksum mismatch' }
# Re-extract verified contents each time, including Zig's standard library.
Expand-Archive -LiteralPath $archive -DestinationPath $cache -Force
$env:ZIG = Join-Path $cache "$name/zig.exe"
if (!$env:ZIG_GLOBAL_CACHE_DIR) { $env:ZIG_GLOBAL_CACHE_DIR = Join-Path $workspace 'target/zig-global-cache' }
if ((& $env:ZIG version) -ne '0.16.0' -or $LASTEXITCODE -ne 0) { throw 'Expected Zig 0.16.0' }
Write-Output "Verified Zig: $env:ZIG"
