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
$releaseTool = Join-Path $root 'outputs\cargo-target\x86_64-pc-windows-gnu\release\antidefender-release.exe'
if (-not (Test-Path -LiteralPath $buildScript -PathType Leaf)) {
    throw "Rust build bootstrap script is missing: $buildScript"
}

& (Join-Path $PSHOME 'pwsh.exe') -NoLogo -NoProfile -File $buildScript -Action ReleaseTool
if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $releaseTool -PathType Leaf)) {
    throw "Rust release orchestration build failed with exit code $LASTEXITCODE."
}

$action = if ($ValidateOnly) { 'validate' } else { 'release' }
& $releaseTool $action
if ($LASTEXITCODE -ne 0) {
    throw "Rust release action '$action' failed with exit code $LASTEXITCODE."
}
