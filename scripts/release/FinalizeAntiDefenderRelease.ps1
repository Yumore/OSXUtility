[CmdletBinding()]
param(
    [switch]$SkipAssetPreparation,
    [switch]$ValidateOnly
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSEdition -ne 'Core' -or $PSVersionTable.PSVersion.Major -lt 7) {
    throw 'Run the release wrapper under PowerShell 7.'
}
if ($ValidateOnly -and -not $SkipAssetPreparation) {
    throw 'ValidateOnly requires -SkipAssetPreparation so validation cannot refresh local assets.'
}
if ($SkipAssetPreparation -and -not $ValidateOnly) {
    throw '-SkipAssetPreparation is restricted to validation-only runs.'
}

$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
$buildScript = Join-Path $root 'scripts\BuildRust.ps1'
if (-not (Test-Path -LiteralPath $buildScript -PathType Leaf)) {
    throw "Rust build bootstrap script is missing: $buildScript"
}

$buildArguments = @('-Action', 'FinalizeRelease')
if ($SkipAssetPreparation) {
    $buildArguments += '-SkipAssetPreparation'
}
if ($ValidateOnly) {
    $buildArguments += '-ValidateOnly'
}
& (Join-Path $PSHOME 'pwsh.exe') -NoLogo -NoProfile -File $buildScript @buildArguments
if ($LASTEXITCODE -ne 0) {
    throw "Rust release finalization failed with exit code $LASTEXITCODE."
}
