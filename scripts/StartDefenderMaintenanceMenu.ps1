[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$mainExecutable = Join-Path $projectRoot 'AntiDefender.exe'
if (-not (Test-Path -LiteralPath $mainExecutable -PathType Leaf)) {
    throw "Rust main application is missing: $mainExecutable"
}

Start-Process -FilePath $mainExecutable -WorkingDirectory $projectRoot
