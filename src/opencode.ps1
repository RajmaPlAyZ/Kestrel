# This command is on PATH only inside Kestrel shells.
$launcher = Get-Command opencode -All -CommandType Application,ExternalScript -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -ne $PSCommandPath } |
    Select-Object -First 1
if (-not $launcher) {
    Write-Error 'OpenCode CLI was not found. Install it from Agent settings or add it to PATH.'
    return
}

$interactive = $args.Count -eq 0 -or (
    $args.Count -eq 1 -and -not $args[0].StartsWith('-') -and
    (Test-Path -LiteralPath $args[0] -PathType Container)
)
if ($interactive) {
    $version = & $launcher.Path --version 2>$null | Out-String
    if ($version -match '(?im)^\s*(?:opencode\s+)?v?([0-9]+)\.[0-9]+\.[0-9]+') {
        if ([int]$Matches[1] -ge 2) {
            & $launcher.Path --standalone @args
            return
        }
    }
}
& $launcher.Path @args
