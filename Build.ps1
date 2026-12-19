[CmdletBinding()]
param(
    [switch]$Check,
    [switch]$Offline,
    [string]$AppFile,
    [string]$TargetDir = $env:CARGO_TARGET_DIR
)

$ErrorActionPreference = 'Stop'
$target = 'x86_64-pc-windows-msvc'
$priorFlags = $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS
$priorEncoded = $env:CARGO_ENCODED_RUSTFLAGS
$priorDir = $env:CARGO_TARGET_DIR
$priorApp = $env:AYURUST_APP_FILE
$registration = $null
if ($AppFile) { $registration = (Resolve-Path -LiteralPath $AppFile).ProviderPath }

function Invoke-AyuCargo {
    param([string[]]$Arguments)
    & cargo @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "cargo $($Arguments[0]) failed ($LASTEXITCODE)"
    }
}

Push-Location -LiteralPath $PSScriptRoot
try {
    $env:AYURUST_APP_FILE = $null
    foreach ($exe in @('cargo.exe', 'rustc.exe', 'cl.exe', 'link.exe', 'rc.exe')) {
        if (-not (Get-Command -Name $exe -ErrorAction SilentlyContinue)) {
            throw "Missing $exe. Open the x64 Native Tools Command Prompt with Rust and the Windows SDK installed."
        }
    }
    if ([string]::IsNullOrWhiteSpace($TargetDir)) { $TargetDir = Join-Path $PSScriptRoot 'target' }
    $env:CARGO_TARGET_DIR = [System.IO.Path]::GetFullPath($TargetDir)
    $common = @('--locked')
    if (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'vendor\config.toml')) {
        $common += @('--config', 'vendor/config.toml')
    }
    if ($Offline) { $common += '--offline' }
    if ($Check) {
        Invoke-AyuCargo -Arguments @('fmt', '--all', '--check')
        Invoke-AyuCargo -Arguments (@('clippy','--all-targets') + $common + @('--','-D','warnings'))
        Invoke-AyuCargo -Arguments (@('test','--all-targets') + $common)
    }
    if ($registration) {
        Write-Warning 'The selected Telegram app identity will be present in compiled artifacts and can be extracted from the executable.'
        $env:AYURUST_APP_FILE = $registration
    }
    # Keep local paths out of Rust diagnostics embedded in distributable code.
    # Native libraries may keep their own __FILE__ values. Use a neutral cargo
    # cache for published builds and check the executable before packaging.
    $flags = @('-C', 'target-feature=+crt-static')
    $cargoHome = $env:CARGO_HOME
    if (!$cargoHome) { $cargoHome = Join-Path $env:USERPROFILE '.cargo' }
    $locations = @(
        @{ Root = $env:USERPROFILE; Alias = '/build/user' }
        @{ Root = $env:RUSTUP_HOME; Alias = '/build/rust' }
        @{ Root = $cargoHome; Alias = '/build/cargo' }
        @{ Root = $PSScriptRoot; Alias = '/build/ayurust' }
        @{ Root = $env:CARGO_TARGET_DIR; Alias = '/build/target' }
    )
    foreach ($entry in $locations) {
        if (!$entry.Root) { continue }
        $base = [IO.Path]::GetFullPath($entry.Root).TrimEnd('\', '/')
        if ($base.Length -le 3) { continue }
        foreach ($prefix in @($base, $base.Replace('\', '/'), ('\\?\' + $base))) {
            $flags += '--remap-path-prefix=' + $prefix + '=' + $entry.Alias
        }
    }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    Invoke-AyuCargo -Arguments (@('build','--release','--target',$target) + $common)
    $binary = Join-Path $env:CARGO_TARGET_DIR "$target\release\AyuRust.exe"
    Get-FileHash -LiteralPath $binary -Algorithm SHA256 | Format-List
}
finally {
    $env:AYURUST_APP_FILE = $priorApp
    $env:CARGO_TARGET_DIR = $priorDir
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = $priorFlags
    $env:CARGO_ENCODED_RUSTFLAGS = $priorEncoded
    Pop-Location
}
