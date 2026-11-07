[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$LogPath,
    [Parameter(Mandatory = $true)][string]$ChocolateyPath,
    [switch]$Apply,
    [string]$ConfirmationPhrase
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$toolRoot = Split-Path -Parent $PSScriptRoot
$cliPath = Join-Path $toolRoot 'antidefender-cli.exe'
if (-not (Test-Path -LiteralPath $cliPath -PathType Leaf)) {
    [Console]::Error.WriteLine("Rust CLI not found: $cliPath. Build AntiDefender before using this compatibility entry.")
    exit 2
}

$nativeArguments = [System.Collections.Generic.List[string]]::new()
$nativeArguments.Add('-Mode=UpdateSoftware')
$nativeArguments.Add('-Engine=Chocolatey')
$nativeArguments.Add('-ChocolateyPath')
$nativeArguments.Add([System.IO.Path]::GetFullPath($ChocolateyPath))
$nativeArguments.Add('-LogPath')
$nativeArguments.Add([System.IO.Path]::GetFullPath($LogPath))
if ($Apply) { $nativeArguments.Add('-Apply') }
if ($PSBoundParameters.ContainsKey('ConfirmationPhrase')) {
    $nativeArguments.Add('-ConfirmationPhrase')
    $nativeArguments.Add($ConfirmationPhrase)
}

[Console]::Out.WriteLine('Chocolatey 与 Microsoft Store 更新由 Rust 更新引擎执行。')
[Console]::Out.WriteLine('执行更新需要显式传入 -Apply -ConfirmationPhrase UPDATE-SOFTWARE。')
$nativeArgumentArray = $nativeArguments.ToArray()
try {
    & $cliPath @nativeArgumentArray
    $cliExitCode = $LASTEXITCODE
} catch {
    [Console]::Error.WriteLine("Unable to start Rust CLI: $($_.Exception.Message)")
    exit 2
}
if ($null -eq $cliExitCode) {
    [Console]::Error.WriteLine('Rust CLI did not return an exit code.')
    exit 2
}
exit [int]$cliExitCode
