[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$RequestPath,
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$RequestHash
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$toolRoot = if (-not [string]::IsNullOrWhiteSpace($env:ANTI_DEFENDER_PROJECT_ROOT)) {
    [IO.Path]::GetFullPath($env:ANTI_DEFENDER_PROJECT_ROOT)
}
else {
    [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
}
$cliPath = Join-Path $toolRoot 'antidefender-cli.exe'
if (-not (Test-Path -LiteralPath $cliPath -PathType Leaf)) {
    [Console]::Error.WriteLine("Rust CLI not found: $cliPath. Build AntiDefender before using this compatibility entry.")
    exit 2
}

$nativeArguments = @(
    '-Mode=ApplyHostsUpdate'
    "-RequestPath=$RequestPath"
    "-RequestHash=$RequestHash"
)
$previousProjectRoot = $env:ANTI_DEFENDER_PROJECT_ROOT
try {
    $env:ANTI_DEFENDER_PROJECT_ROOT = $toolRoot
    & $cliPath @nativeArguments
    $cliExitCode = $LASTEXITCODE
}
catch {
    [Console]::Error.WriteLine("Unable to start Rust CLI: $($_.Exception.Message)")
    exit 2
}
finally {
    $env:ANTI_DEFENDER_PROJECT_ROOT = $previousProjectRoot
}
if ($null -eq $cliExitCode) {
    [Console]::Error.WriteLine('Rust CLI did not return an exit code.')
    exit 2
}
exit [int]$cliExitCode
