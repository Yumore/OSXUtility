[CmdletBinding()]
param(
    [switch]$MainOnly,
    [string]$LauncherOutputPath
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSEdition -ne 'Core' -or $PSVersionTable.PSVersion.Major -lt 7) {
    throw 'Run this build script from PowerShell 7 (pwsh.exe); Windows PowerShell 5.1 is not supported.'
}

$toolRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if ($MainOnly -and -not [string]::IsNullOrWhiteSpace($LauncherOutputPath)) {
    throw 'LauncherOutputPath cannot be combined with MainOnly; the main program is built to the project root.'
}

$rustBuildScript = Join-Path $toolRoot 'scripts\BuildRust.ps1'
$pwshPath = Join-Path $PSHOME 'pwsh.exe'
if (-not (Test-Path -LiteralPath $rustBuildScript -PathType Leaf)) {
    throw "Rust build bootstrap script is missing: $rustBuildScript"
}
if (-not (Test-Path -LiteralPath $pwshPath -PathType Leaf)) {
    throw "PowerShell 7 executable is missing: $pwshPath"
}

$buildArguments = @('-Action', 'BuildMain')
if ($MainOnly) {
    $buildArguments += '-MainOnly'
}
if (-not [string]::IsNullOrWhiteSpace($LauncherOutputPath)) {
    $buildArguments += @('-LauncherOutputPath', $LauncherOutputPath)
}
& $pwshPath -NoLogo -NoProfile -File $rustBuildScript @buildArguments
if ($LASTEXITCODE -ne 0) {
    throw "Rust main deployment failed with exit code $LASTEXITCODE."
}
Write-Host 'Rust GUI, CLI, and SHA-256 manifest deployed by antidefender-release.'
