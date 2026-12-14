param([string]$MakeNsis, [string]$OutputDirectory)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$target = Join-Path $root 'target'
$output = if ($OutputDirectory) {
    $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
} else {
    Join-Path $target 'distribution'
}
$art = Join-Path $target 'installer-art'
New-Item -ItemType Directory -Force -Path $output, $art | Out-Null

$app = Get-Item -LiteralPath (Join-Path $target 'release/kestrel-native.exe')
$version = $app.VersionInfo.ProductVersion
$manifest = Get-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Raw
if ($version -notmatch '^\d+\.\d+\.\d+$' -or $manifest -notmatch '(?m)^version = "([^"]+)"\r?$' -or $Matches[1] -ne $version) {
    throw 'Build the release executable for the current Cargo version first.'
}

$portable = Join-Path $output "Kestrel_${version}_x64.exe"
if (Test-Path -LiteralPath $portable) {
    try {
        [IO.File]::Open($portable, 'Open', 'Write', 'ReadWrite').Dispose()
    } catch {
        throw "Cannot replace '$portable'. Close that copy of Kestrel or pass -OutputDirectory to package into a different directory."
    }
}

if (!$MakeNsis) {
    $compiler = Get-Command makensis.exe -ErrorAction SilentlyContinue
    if ($compiler) {
        $MakeNsis = $compiler.Source
    } else {
        $tools = Join-Path $target 'toolchains'
        $archive = Join-Path $tools 'nsis-3.12.zip'
        $checksum = '56581F90DB321581C5381193D796FFFCF2D24B2F8FED2160A6C6A3BAA67F2C4F'
        New-Item -ItemType Directory -Force -Path $tools | Out-Null
        if (!(Test-Path -LiteralPath $archive)) {
            $partial = "$archive.partial"
            $sources = @(
                'https://downloads.sourceforge.net/project/nsis/NSIS%203/3.12/nsis-3.12.zip',
                'https://distfiles.macports.org/nsis/nsis-3.12.zip'
            )
            foreach ($source in $sources) {
                try {
                    Invoke-WebRequest $source -OutFile $partial -TimeoutSec 60
                    if ((Get-FileHash -LiteralPath $partial -Algorithm SHA256).Hash -eq $checksum) {
                        Move-Item -LiteralPath $partial -Destination $archive
                        break
                    }
                    Write-Warning "NSIS archive checksum did not match from $source"
                } catch {
                    Write-Warning $_.Exception.Message
                }
            }
            if (!(Test-Path -LiteralPath $archive)) {
                throw 'Could not download an NSIS archive matching the pinned checksum.'
            }
        }
        if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $checksum) {
            throw 'Cached NSIS archive checksum mismatch.'
        }
        Expand-Archive -LiteralPath $archive -DestinationPath $tools -Force
        $MakeNsis = Join-Path $tools 'nsis-3.12/makensis.exe'
    }
}

Add-Type -AssemblyName System.Drawing
$logo = [System.Drawing.Image]::FromFile((Join-Path $root 'assets/kestrel.png'))
$panelPath = Join-Path $art 'welcome.bmp'
$headerPath = Join-Path $art 'header.bmp'
try {
    $panel = [System.Drawing.Bitmap]::new(164, 314, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $graphics = [System.Drawing.Graphics]::FromImage($panel)
    $gradient = [System.Drawing.Drawing2D.LinearGradientBrush]::new(
        [System.Drawing.Rectangle]::new(0, 0, 164, 314),
        [System.Drawing.Color]::FromArgb(0, 23, 31),
        [System.Drawing.Color]::FromArgb(1, 58, 99),
        50.0
    )
    $line = [System.Drawing.Pen]::new([System.Drawing.Color]::FromArgb(55, 102, 133))
    $accent = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::FromArgb(137, 201, 245))
    try {
        $graphics.SmoothingMode = 'AntiAlias'
        $graphics.InterpolationMode = 'HighQualityBicubic'
        $graphics.FillRectangle($gradient, 0, 0, 164, 314)
        for ($offset = 0; $offset -le 72; $offset += 18) {
            $graphics.DrawLine($line, 0, (205 + $offset), 163, (144 + $offset))
        }
        $graphics.DrawImage($logo, 39, 91, 86, 86)
        $graphics.FillRectangle($accent, 25, 282, 114, 2)
        $panel.Save($panelPath, [System.Drawing.Imaging.ImageFormat]::Bmp)
    } finally {
        $accent.Dispose()
        $line.Dispose()
        $gradient.Dispose()
        $graphics.Dispose()
        $panel.Dispose()
    }
    $header = [System.Drawing.Bitmap]::new(150, 57, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $graphics = [System.Drawing.Graphics]::FromImage($header)
    try {
        $graphics.InterpolationMode = 'HighQualityBicubic'
        $graphics.Clear([System.Drawing.Color]::White)
        $graphics.DrawImage($logo, 89, 7, 43, 43)
        $header.Save($headerPath, [System.Drawing.Imaging.ImageFormat]::Bmp)
    } finally {
        $graphics.Dispose()
        $header.Dispose()
    }
} finally {
    $logo.Dispose()
}

$setup = Join-Path $output "Kestrel_${version}_x64-setup.exe"
$notices = Join-Path $output 'THIRD-PARTY-LICENSE.txt'
$licenseSources = [ordered]@{
    'Distribution notices' = 'THIRD-PARTY-LICENSE.txt'
    'Herdr' = 'herdr/LICENSE'
    'Ghostty VT' = 'herdr/vendor/libghostty-vt/LICENSE'
    'Iced Terminal' = 'vendor/iced_term/LICENSE'
    'Material Icons' = 'assets/fonts/LICENSE'
    'JetBrains icons' = 'assets/jetbrains/LICENSE.txt'
    'JetBrains Rust icons' = 'assets/jetbrains/LICENSE-rust.txt'
    'Agent artwork' = 'assets/agents/LICENSE'
}
$licenseSources.GetEnumerator() | ForEach-Object {
    "=== $($_.Key) ==="
    Get-Content -LiteralPath (Join-Path $root $_.Value) -Raw
} | Set-Content -LiteralPath $notices -Encoding utf8
$nsisArgs = @(
    '/V3', "/DVERSION=$version", "/DAPP_EXE=$($app.FullName)", "/DSETUP_EXE=$setup",
    "/DAPP_ICON=$(Join-Path $root 'assets/kestrel.ico')", "/DLICENSE_FILE=$notices",
    "/DPATH_SCRIPT=$(Join-Path $PSScriptRoot 'kestrel-path.ps1')",
    "/DHEADER_BITMAP=$headerPath", "/DWELCOME_BITMAP=$panelPath", (Join-Path $PSScriptRoot 'kestrel-installer.nsi')
)
& $MakeNsis @nsisArgs
if ($LASTEXITCODE -ne 0) { throw "NSIS failed ($LASTEXITCODE)." }
Copy-Item -LiteralPath $app.FullName -Destination $portable
Get-FileHash -LiteralPath $portable, $setup | ForEach-Object {
    "$($_.Hash.ToLowerInvariant())  $(Split-Path -Leaf $_.Path)"
} | Set-Content -LiteralPath (Join-Path $output 'SHA256SUMS.txt') -Encoding ascii
Get-Item -LiteralPath $portable, $setup
