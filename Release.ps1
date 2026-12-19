# Always rebuild the public (bring-your-own Telegram application) variant.
# Do not package arbitrary executables, environment registrations or profiles.
[CmdletBinding()]
param(
    [switch]$Offline,
    [switch]$Check,
    [switch]$Installer,
    [string]$MakeNSIS = 'makensis.exe',
    [string]$TargetDir = $env:CARGO_TARGET_DIR,
    [string]$OutDir = (Join-Path $PSScriptRoot 'dist')
)
$ErrorActionPreference = 'Stop'
if ($env:AYURUST_APP_FILE) {
    throw 'Unset AYURUST_APP_FILE in this shell before creating a public release.'
}
if (!$TargetDir) { $TargetDir = Join-Path $PSScriptRoot 'target' }
$targetDir = [IO.Path]::GetFullPath($TargetDir)
$outDir = [IO.Path]::GetFullPath($OutDir)
& (Join-Path $PSScriptRoot 'Build.ps1') -Offline:$Offline -Check:$Check -TargetDir $targetDir
$exe = Join-Path $targetDir 'x86_64-pc-windows-msvc\release\AyuRust.exe'
& (Join-Path $PSScriptRoot 'packaging\Check-Binary.ps1') -Path $exe

# The allow-list applies even when the source tree has untracked local files.
$ru = -join ([char[]](0x041D,0x0410,0x0427,0x0410,0x0422,0x042C))
$entries = [ordered]@{
    'AyuRust.exe' = $exe
    'Demo.cmd' = Join-Path $PSScriptRoot 'packaging\Demo.cmd'
    'START-HERE.txt' = Join-Path $PSScriptRoot 'packaging\START.en.txt'
    "$ru.txt" = Join-Path $PSScriptRoot 'packaging\START.ru.txt'
    'Install-AyuEmoji.ps1' = Join-Path $PSScriptRoot 'Install-AyuEmoji.ps1'
    'LICENSE.txt' = Join-Path $PSScriptRoot 'LICENSE.txt'
    'THIRD-PARTY.txt' = Join-Path $PSScriptRoot 'THIRD-PARTY.txt'
    'RUST-LIBRARY.html' = Join-Path $PSScriptRoot 'RUST-LIBRARY.html'
}
Add-Type -AssemblyName System.IO.Compression.FileSystem
$null = [IO.Directory]::CreateDirectory($outDir)
$name = 'AyuRust-Windows-x64.zip'
$zipPath = Join-Path $outDir $name
$tmp = Join-Path $outDir ([guid]::NewGuid().ToString() + '.partial')
$hashes = @{}
try {
    $zip = [IO.Compression.ZipFile]::Open($tmp, [IO.Compression.ZipArchiveMode]::Create, [Text.Encoding]::UTF8)
    try {
        foreach ($item in $entries.GetEnumerator()) {
            $source = Get-Item -LiteralPath $item.Value -Force
            if ($source.PSIsContainer -or ($source.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
                throw 'Release inputs must be regular files.'
            }
            $key = 'AyuRust/' + $item.Key
            $hashes[$key] = (Get-FileHash -LiteralPath $source.FullName -Algorithm SHA256).Hash
            $null = [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $source.FullName, $key)
        }
    }
    finally { $zip.Dispose() }

    $zip = [IO.Compression.ZipFile]::OpenRead($tmp)
    try {
        if ($zip.Entries.Count -ne $hashes.Count) { throw 'Unexpected entry count.' }
        foreach ($item in $zip.Entries) {
            $stream = $item.Open()
            try { $actual = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash }
            finally { $stream.Dispose() }
            if ($hashes[$item.FullName] -ne $actual) { throw 'Archive content check failed.' }
        }
    }
    finally { $zip.Dispose() }

    if ([IO.File]::Exists($zipPath)) {
        $backup = $tmp + '.previous'
        [IO.File]::Replace($tmp, $zipPath, $backup)
        [IO.File]::Delete($backup)
    }
    else { [IO.File]::Move($tmp, $zipPath) }
    $digest = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $sum = "$digest  $name" + [char]10 + $hashes['AyuRust/AyuRust.exe'].ToLowerInvariant() + '  AyuRust/AyuRust.exe' + [char]10
    [IO.File]::WriteAllText((Join-Path $outDir 'SHA256SUMS.txt'), $sum, [Text.Encoding]::ASCII)
    Write-Output $sum
}
finally {
    if ([IO.File]::Exists($tmp)) { [IO.File]::Delete($tmp) }
}

if ($Installer) {
    & (Join-Path $PSScriptRoot 'packaging\Make-Setup.ps1') -OutDir $outDir -MakeNSIS $MakeNSIS -Check:$Check
}
