# Optional personal import of AyuGram Desktop's Mac emoji into the local UI cache.
# The app checks the SHA-256 of all eight original files before decoding them.
[CmdletBinding(DefaultParameterSetName='Folder')]
param(
    [Parameter(ParameterSetName='Folder', Mandatory=$true)][string]$Source,
    [Parameter(ParameterSetName='GitHub', Mandatory=$true)][switch]$Download,
    [string]$Binary=(Join-Path $PSScriptRoot 'AyuRust.exe')
)
$ErrorActionPreference='Stop'
$exe=(Resolve-Path -LiteralPath $Binary).Path
$stage=$null
$created=@()
try {
    if ($Download) {
        $stage=Join-Path ([System.IO.Path]::GetTempPath()) ('ayurust-emoji-'+[Guid]::NewGuid().ToString('N'))
        $null=New-Item -ItemType Directory -Path $stage
        $base='https://raw.githubusercontent.com/AyuGram/AyuGramDesktop/d4b7546e77f93ac4c9bb53a3fcf7e9ffbbecf1b5/Telegram/Resources/emoji'
        foreach($i in 1..8) {
            $leaf="emoji_$i.webp"
            $path=Join-Path $stage $leaf
            $created+=$path
            Invoke-WebRequest -Uri "$base/$leaf" -OutFile $path -UseBasicParsing -TimeoutSec 45
        }
        $Source=$stage
    }
    $dir=(Resolve-Path -LiteralPath $Source).Path
    $process=Start-Process -FilePath $exe -ArgumentList ('--prepare-ayu-emoji "'+$dir+'"') -WindowStyle Hidden -Wait -PassThru
    if ($process.ExitCode -ne 0){throw 'Failed to verify or prepare the Mac emoji set. Use the original files from AyuGram Desktop v7.2.9.'}
    Write-Output 'Mac emoji installed. Restart AyuRust to use them.'
} finally {
    foreach($item in $created){
        if(Test-Path -LiteralPath $item -PathType Leaf){Remove-Item -LiteralPath $item}
    }
    if($stage -and (Test-Path -LiteralPath $stage -PathType Container)){[System.IO.Directory]::Delete($stage,$false)}
}
