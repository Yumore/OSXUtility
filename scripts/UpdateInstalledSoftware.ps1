[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$LogPath,
    [switch]$RuntimePrepared,
    [switch]$StoreOnly,
    [switch]$StorePrepared,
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

$engine = if ($StoreOnly) { 'StoreOnly' } else { 'WinGet' }
$nativeArguments = [System.Collections.Generic.List[string]]::new()
$nativeArguments.Add('-Mode=UpdateSoftware')
$nativeArguments.Add("-Engine=$engine")
$nativeArguments.Add('-LogPath')
$nativeArguments.Add([System.IO.Path]::GetFullPath($LogPath))
if ($Apply) { $nativeArguments.Add('-Apply') }
if ($PSBoundParameters.ContainsKey('ConfirmationPhrase')) {
    $nativeArguments.Add('-ConfirmationPhrase')
    $nativeArguments.Add($ConfirmationPhrase)
}
if ($RuntimePrepared -or $StorePrepared) {
    [Console]::Out.WriteLine('RuntimePrepared/StorePrepared 仅为旧版兼容参数；Rust 更新引擎自行检查所需组件。')
}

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
