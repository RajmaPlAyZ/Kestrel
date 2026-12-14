param(
    [ValidateSet('Add', 'Remove')]
    [string]$Mode = $env:KESTREL_PATH_MODE,
    [string]$InstallDir = $env:KESTREL_PATH_DIRECTORY
)

$ErrorActionPreference = 'Stop'
if ($Mode -notin @('Add', 'Remove')) {
    throw 'Choose Add or Remove to update the Kestrel PATH entry.'
}
$registry = [Microsoft.Win32.RegistryKey]::OpenBaseKey('CurrentUser', 'Registry64')
$environment = $registry.CreateSubKey('Environment')
$installer = $registry.CreateSubKey('Software\Kestrel\Installer')
$raw = [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames

function Normalize-PathEntry([string]$Entry) {
    $Entry.Trim().Trim('"').TrimEnd([char[]]@('\', '/'))
}

try {
    $original = [string]$environment.GetValue('Path', '', $raw)
    $kind = if ($environment.GetValueNames() -contains 'Path') {
        $environment.GetValueKind('Path')
    } else {
        [Microsoft.Win32.RegistryValueKind]::ExpandString
    }
    if ($kind -notin @('String', 'ExpandString')) {
        throw 'The Windows user Path has an unexpected registry type.'
    }

    $entries = [System.Collections.Generic.List[string]]::new()
    if ($original.Length) {
        $entries.AddRange($original.Split(';'))
    }
    $owned = [string]$installer.GetValue('PathOwned', '', $raw)
    if ($owned) {
        for ($i = $entries.Count - 1; $i -ge 0; $i--) {
            if ($entries[$i] -eq $owned) {
                $entries.RemoveAt($i)
                break
            }
        }
    }

    $newOwned = ''
    if ($Mode -eq 'Add') {
        if (!$InstallDir -or $InstallDir.Contains(';')) {
            throw 'Choose an installation directory without a semicolon to add Kestrel to Path.'
        }
        $normalized = Normalize-PathEntry $InstallDir
        $present = $entries | Where-Object {
            (Normalize-PathEntry ([Environment]::ExpandEnvironmentVariables($_))) -eq $normalized
        } | Select-Object -First 1
        if (!$present) {
            $entries.Add($InstallDir)
            $newOwned = $InstallDir
        }
    }
    $updated = $entries -join ';'
    if ($updated.Length -gt 32767) {
        throw 'The Windows user Path is too long to add Kestrel.'
    }
    if ($updated -cne $original) {
        $environment.SetValue('Path', $updated, $kind)
    }
    if ($newOwned) {
        $installer.SetValue('PathOwned', $newOwned, 'String')
    } else {
        $installer.DeleteValue('PathOwned', $false)
    }
} finally {
    $installer.Dispose()
    $environment.Dispose()
    $registry.Dispose()
}
