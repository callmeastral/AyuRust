# Local release hygiene. This is not an audit of the program or its dependencies.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Path)

$ErrorActionPreference = 'Stop'
$file = (Resolve-Path -LiteralPath $Path).ProviderPath
$bytes = [IO.File]::ReadAllBytes($file)
if ($bytes.Length -lt 64 -or $bytes[0] -ne 77 -or $bytes[1] -ne 90) {
    throw 'Expected a Windows executable.'
}

$roots = @($env:USERPROFILE, $env:LOCALAPPDATA, $env:APPDATA, (Split-Path $PSScriptRoot -Parent)) |
    Where-Object { $_ -and $_.Length -gt 3 } | Select-Object -Unique

function Assert-PortablePaths {
    param([string]$Content)
    foreach ($root in $roots) {
        foreach ($spelling in @($root, $root.Replace('\','/'), $root.Replace('\','\\'))) {
            if ($Content.IndexOf($spelling, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
                throw 'Local path in executable. Build outside the user profile with a clean, neutral CARGO_HOME and CARGO_TARGET_DIR.'
            }
        }
    }
    if ($Content -match '(?i)[a-z]:[\\/]users[\\/][^\\/\x00\r\n]{1,80}[\\/]') {
        throw 'Windows user directory in executable.'
    }
}

# Check ANSI/ASCII and UTF-8 as well as both alignments of UTF-16LE.
$text = [Text.Encoding]::UTF8.GetString($bytes)
Assert-PortablePaths $text
if ($text -cmatch '(?<![a-zA-Z0-9_])(?:gh[pousr]_[a-zA-Z0-9]{23,}|github_pat_[a-zA-Z0-9_]{40,}|-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----)') {
    throw 'Potential credential in executable. Inspect the build privately.'
}
$text = $null
foreach ($offset in 0,1) {
    Assert-PortablePaths ([Text.Encoding]::Unicode.GetString($bytes, $offset, $bytes.Length - $offset))
}
Write-Output 'Checked release executable for local paths and credential markers.'
