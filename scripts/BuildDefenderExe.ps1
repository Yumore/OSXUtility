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

$resolvedLauncherOutputPath = $null
if (-not [string]::IsNullOrWhiteSpace($LauncherOutputPath)) {
    $outputsRoot = [IO.Path]::GetFullPath((Join-Path $toolRoot 'outputs')).TrimEnd([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar)
    $outputsPrefix = $outputsRoot + [IO.Path]::DirectorySeparatorChar
    $resolvedLauncherOutputPath = [IO.Path]::GetFullPath($LauncherOutputPath)
    if (-not $resolvedLauncherOutputPath.StartsWith($outputsPrefix, [StringComparison]::OrdinalIgnoreCase)) {
        throw 'LauncherOutputPath must be inside the project outputs directory.'
    }
}

$rustBuildScript = Join-Path $toolRoot 'scripts\BuildRust.ps1'
$releaseTool = Join-Path $toolRoot 'outputs\cargo-target\x86_64-pc-windows-gnu\release\antidefender-release.exe'
if (-not (Test-Path -LiteralPath $rustBuildScript -PathType Leaf)) {
    throw "Rust build bootstrap script is missing: $rustBuildScript"
}
$pwshPath = Join-Path $PSHOME 'pwsh.exe'
if (-not (Test-Path -LiteralPath $pwshPath -PathType Leaf)) {
    throw "PowerShell 7 executable is missing: $pwshPath"
}

$env:ANTI_DEFENDER_PROJECT_ROOT = $toolRoot
& $pwshPath -NoLogo -NoProfile -File $rustBuildScript -Action ReleaseTool
if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $releaseTool -PathType Leaf)) {
    throw "Rust release orchestration build failed with exit code $LASTEXITCODE."
}

$releaseArguments = @('build-main')
if ($null -ne $resolvedLauncherOutputPath) {
    $releaseArguments += @('--launcher-output', $resolvedLauncherOutputPath)
}
& $releaseTool @releaseArguments
if ($LASTEXITCODE -ne 0) {
    throw "Rust main deployment failed with exit code $LASTEXITCODE."
}
Write-Host 'Rust GUI, CLI, and SHA-256 manifest deployed by antidefender-release.'