# Internal smoke test, invoked by Make-Setup.ps1 -Check.
# Only the test build with matching sandbox paths is executed.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Root,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{32}$')][string]$Nonce,
    [Parameter(Mandatory)][string]$Payload
)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
$parent=Split-Path $Root -Parent
$installer=Join-Path $parent 'smoke.exe'
$key="HKCU:\Software\AyuRustSetupTests\$Nonce"
if ((Split-Path $parent -Leaf) -ne "setup-work-$Nonce" -or
    $Root -ne (Join-Path $parent 'Install test') -or $Payload -ne (Join-Path $parent 'payload') -or
    (Test-Path -LiteralPath $Root) -or (Test-Path -LiteralPath $key) -or
    [Diagnostics.FileVersionInfo]::GetVersionInfo($installer).ProductName -ne 'AyuRust Setup Test') {
    throw 'Invalid installer sandbox.'
}
$desktop=Join-Path $Root 'Рабочий стол'
$menu=Join-Path $Root 'Меню\AyuRust'
$client=Join-Path $Root 'Программы\AyuRust\current'
$target=Join-Path $client 'AyuRust.exe'
$uninstall=Join-Path $client 'Uninstall.exe'
$demo=Join-Path $menu 'AyuRust Demo.lnk'
$normal=Join-Path $menu 'AyuRust.lnk'
$shortcut=Join-Path $desktop 'AyuRust.lnk'
$additional=Join-Path $client 'user-file.txt'
$sentinel="local-$Nonce"
function Invoke-AyuSetupCheck {
    param([int]$Expected=0,[string]$File=$installer,[string]$Options='/S')
    $proc=Start-Process -FilePath $File -WorkingDirectory $Root -WindowStyle Hidden -PassThru -ArgumentList $Options
    try {
        if (!$proc.WaitForExit(60000)) { throw 'Installer test timeout.' }
        if ($proc.ExitCode -ne $Expected) { throw "Expected exit $Expected, received $($proc.ExitCode)." }
    }
    finally { $proc.Dispose() }
}
function Assert-AyuSetupLink {
    param([string]$Path,[string]$Arguments)
    if (!(Test-Path -LiteralPath $Path -PathType Leaf)) { throw 'Missing test shortcut.' }
    $shell=New-Object -ComObject WScript.Shell
    $link=$shell.CreateShortcut($Path)
    try {
        if ($link.TargetPath -ne $target -or $link.Arguments -ne $Arguments -or $link.WorkingDirectory -ne $client) {
            throw 'Test shortcut does not open the expected client.'
        }
    }
    finally {
        $null=[Runtime.InteropServices.Marshal]::ReleaseComObject($link)
        $null=[Runtime.InteropServices.Marshal]::ReleaseComObject($shell)
    }
}
function Assert-AyuSetupContents {
    foreach ($file in Get-ChildItem -File -LiteralPath $Payload) {
        $installed=Join-Path $client $file.Name
        if ((Get-FileHash -LiteralPath $file.FullName).Hash -ne (Get-FileHash -LiteralPath $installed).Hash) {
            throw "Changed file: $($file.Name)"
        }
    }
    if (!(Test-Path -LiteralPath $uninstall -PathType Leaf) -or
        (Get-ItemProperty -LiteralPath $key).InstallLocation -ne $client) { throw 'Incomplete test install.' }
}

$null=[IO.Directory]::CreateDirectory($desktop)
[IO.File]::WriteAllText($shortcut,$sentinel)
Invoke-AyuSetupCheck
Assert-AyuSetupContents
Assert-AyuSetupLink $normal ''
Assert-AyuSetupLink $demo '--demo --local-emoji'
if ([IO.File]::ReadAllText($shortcut) -ne $sentinel) {throw 'Replaced an existing shortcut.'}
[IO.File]::Delete($shortcut)
[IO.File]::WriteAllText((Join-Path $client 'START-HERE.txt'),'previous version')
Invoke-AyuSetupCheck
Assert-AyuSetupContents
Assert-AyuSetupLink $shortcut ''
$busy=[IO.File]::Open($target,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::None)
try { Invoke-AyuSetupCheck -Expected 11 }
finally { $busy.Dispose() }
[IO.File]::WriteAllText($additional,$sentinel)
Invoke-AyuSetupCheck -Expected 17
Assert-AyuSetupContents
[IO.File]::WriteAllText($normal,$sentinel)
# Run a copy with _?= so WaitForExit observes the actual uninstaller.
$remove=Join-Path $Root 'remove.exe'
[IO.File]::Copy($uninstall,$remove)
Invoke-AyuSetupCheck -File $remove -Options ("/S _?="+$client)
if ((Test-Path -LiteralPath $key) -or (Test-Path -LiteralPath $demo) -or (Test-Path -LiteralPath $shortcut) -or
    (Test-Path -LiteralPath $target) -or [IO.File]::ReadAllText($normal) -ne $sentinel -or
    [IO.File]::ReadAllText($additional) -ne $sentinel) { throw 'Uninstaller smoke test failed.' }
Invoke-AyuSetupCheck -Expected 10
if ([IO.File]::ReadAllText($additional) -ne $sentinel -or (Test-Path -LiteralPath $target)) {
    throw 'Installer modified an unowned directory.'
}
Write-Output 'Setup smoke checks passed. Install, update, busy client, mixed folder, shortcuts, uninstall, occupied target.'
