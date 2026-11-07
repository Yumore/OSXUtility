[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$projectRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$cliPath = Join-Path $projectRoot 'antidefender-cli.exe'
if (-not (Test-Path -LiteralPath $cliPath -PathType Leaf)) {
    [Console]::Error.WriteLine("Rust CLI not found: $cliPath. Build AntiDefender before using this compatibility entry.")
    exit 2
}

try {
    & $cliPath 'defender' 'engine-check'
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
