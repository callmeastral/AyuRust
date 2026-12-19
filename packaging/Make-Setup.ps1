# Package the same eight files as Release.ps1. Only the test build gets
# a sandbox path. The production installer never embeds the build directory.
[CmdletBinding()]
param(
    [string]$OutDir = (Join-Path (Split-Path $PSScriptRoot -Parent) 'dist'),
    [string]$MakeNSIS = 'makensis.exe',
    [switch]$Check
)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
if ($env:AYURUST_APP_FILE) { throw 'Unset AYURUST_APP_FILE for public builds.' }
$project = Split-Path -Parent $PSScriptRoot
$dir = (Resolve-Path -LiteralPath $OutDir).Path
$bin = (Get-Command -CommandType Application -Name $MakeNSIS -ErrorAction Stop | Select-Object -First 1).Source
$version = (& $bin /VERSION | Out-String).Trim()
if ($version -notmatch '^v3\.(1[3-9]|[2-9][0-9])(?:\..*)?$') { throw 'Use NSIS 3.13 or newer in the 3.x series.' }
$manifest = [IO.File]::ReadAllText((Join-Path $project 'Cargo.toml'))
if ($manifest -notmatch '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"') { throw 'Invalid version.' }
$appVersion=$Matches[1]
$name='AyuRust-Windows-x64.zip'
$setupName='AyuRust-Setup-x64.exe'
$archive=Join-Path $dir $name
$manifestPath=Join-Path $dir 'SHA256SUMS.txt'
$lines=[IO.File]::ReadAllLines($manifestPath)
$expected=@{}
foreach($line in $lines) {
    if($line -notmatch '^([0-9a-f]{64})  (AyuRust(?:/AyuRust\.exe|-Windows-x64\.zip|-src\.zip|-Setup-x64\.exe))$') { throw 'Unexpected checksum entry.' }
    if($expected.ContainsKey($Matches[2])) {throw 'Duplicate checksum entry.'}
    $expected[$Matches[2]]=$Matches[1]
}
if ((Get-FileHash -Algorithm SHA256 -LiteralPath $archive).Hash -ne $expected[$name]) { throw 'Public ZIP checksum mismatch.' }
$ru=(-join ([char[]](0x041D,0x0410,0x0427,0x0410,0x0422,0x042C)))+'.txt'
$files=@{
    'AyuRust.exe'=$null
    'Demo.cmd'='packaging\Demo.cmd'
    $ru='packaging\START.ru.txt'
    'START-HERE.txt'='packaging\START.en.txt'
    'Install-AyuEmoji.ps1'='Install-AyuEmoji.ps1'
    'LICENSE.txt'='LICENSE.txt'
    'RUST-LIBRARY.html'='RUST-LIBRARY.html'
    'THIRD-PARTY.txt'='THIRD-PARTY.txt'
}
$nonce=[guid]::NewGuid().ToString('N')
$scratch=Join-Path $dir ("setup-work-"+$nonce)
if (Test-Path -LiteralPath $scratch) { throw 'Workspace already exists.' }
$null=New-Item -ItemType Directory -Path $scratch
$payload=Join-Path $scratch 'payload'
$null=New-Item -ItemType Directory -Path $payload
$icon=Join-Path $project 'assets\AyuRust.ico'
$script=Join-Path $PSScriptRoot 'AyuRust.nsi'
function New-AyuSetupBinary {
    param([string]$Output,[string[]]$Definitions=@())
    $options=@('/V2','/WX','/NOCD','/NOCONFIG','/INPUTCHARSET','UTF8',
        "/DPACKAGE=$payload","/DOUTPUT=$Output","/DICONFILE=$icon","/DVERSION=$appVersion","/DINSTALL_KB=$sizeKB") + $Definitions
    & $bin @options $script
    if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $Output -PathType Leaf)) { throw 'NSIS compilation failed.' }
}


try {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip=[IO.Compression.ZipFile]::OpenRead($archive)
    try {
        if ($zip.Entries.Count -ne $files.Count) { throw 'Unexpected file count.' }
        [long]$total=0
        foreach($file in $files.Keys) {
            $entry=$zip.GetEntry('AyuRust/'+$file)
            if (!$entry -or $entry.Length -le 0 -or $entry.Length -gt 160MB) { throw 'Missing or oversized release file.' }
            $total+=$entry.Length
            $dest=Join-Path $payload $file
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,$dest)
            $reference=if ($files[$file]) {
                (Get-FileHash -LiteralPath (Join-Path $project $files[$file]) -Algorithm SHA256).Hash
            } else {
                $expected['AyuRust/AyuRust.exe']
            }
            if (!$reference -or (Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash -ne $reference) {
                throw "Release file mismatch: $file"
            }
        }
        $sizeKB=[int][Math]::Ceiling($total / 1024)+200
    }
    finally { $zip.Dispose() }

    $checkBinary=Join-Path $PSScriptRoot 'Check-Binary.ps1'
    & $checkBinary -Path (Join-Path $payload 'AyuRust.exe')
    if ($Check) {
        $testDir=Join-Path $scratch 'Install test'
        $test=Join-Path $scratch 'smoke.exe'
        New-AyuSetupBinary -Output $test -Definitions @("/DTEST_ROOT=$testDir","/DTEST_ID=$nonce")
        & (Join-Path $PSScriptRoot 'Test-Setup.ps1') -Root $testDir -Nonce $nonce -Payload $payload
    }
    $outputPath=Join-Path $scratch $setupName
    New-AyuSetupBinary -Output $outputPath
    & $checkBinary -Path $outputPath
    $hash=(Get-FileHash -LiteralPath $outputPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $sums=@($lines | Where-Object { !($_.EndsWith("  $setupName")) }) + @("$hash  $setupName")
    $sumFile=Join-Path $scratch 'SHA256SUMS.txt'
    [IO.File]::WriteAllText($sumFile,($sums -join [char]10)+[char]10,[Text.Encoding]::ASCII)
    $publish=Join-Path $dir $setupName
    if ([IO.File]::Exists($publish)) {
        [IO.File]::Replace($outputPath,$publish,(Join-Path $scratch 'previous.exe'))
    } else { [IO.File]::Move($outputPath,$publish) }
    [IO.File]::Replace($sumFile,$manifestPath,(Join-Path $scratch 'previous.txt'))
    Write-Output "$hash  $setupName"
}
finally {
    $actual=(Resolve-Path -LiteralPath $scratch).ProviderPath
    if ($actual -ne [IO.Path]::GetFullPath($scratch) -or
        [IO.Path]::GetDirectoryName($actual) -ne $dir -or
        [IO.Path]::GetFileName($actual) -ne "setup-work-$nonce" -or
        ((Get-Item -LiteralPath $actual -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Unexpected installer scratch directory.'
    }
    foreach ($item in (Get-ChildItem -LiteralPath $actual -Recurse -Force)) {
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Unexpected link in setup workspace.' }
    }
    Remove-Item -LiteralPath $actual -Recurse -Force
}
