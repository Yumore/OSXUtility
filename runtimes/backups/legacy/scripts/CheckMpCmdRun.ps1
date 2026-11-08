[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSEdition -ne 'Core' -or $PSVersionTable.PSVersion.Major -lt 7) {
    throw 'The Defender platform check must run in PowerShell 7.'
}

function Test-DefenderMpCmdRun {
    [CmdletBinding()]
    param()

    $candidates = @()
    $platformRoot = Join-Path $env:ProgramData 'Microsoft\Windows Defender\Platform'
    if (Test-Path -LiteralPath $platformRoot) {
        $platformDirs = Get-ChildItem -LiteralPath $platformRoot -Directory -ErrorAction SilentlyContinue | Sort-Object Name -Descending
        foreach ($platformDir in $platformDirs) { $candidates += Join-Path $platformDir.FullName 'MpCmdRun.exe' }
    }
    if ($env:ProgramFiles) { $candidates += Join-Path $env:ProgramFiles 'Windows Defender\MpCmdRun.exe' }
    $pf86 = ${env:ProgramFiles(x86)}
    if ($pf86 -and $pf86 -ne $env:ProgramFiles) { $candidates += Join-Path $pf86 'Windows Defender\MpCmdRun.exe' }
    $command = Get-Command -Name 'MpCmdRun.exe' -ErrorAction SilentlyContinue
    if ($command) { $candidates += $command.Source }

    foreach ($candidate in $candidates) {
        if (-not $candidate -or -not (Test-Path -LiteralPath $candidate -PathType Leaf)) { continue }
        $version = 'unknown'
        try { $version = (Get-Item -LiteralPath $candidate -ErrorAction Stop).VersionInfo.FileVersion } catch { }
        Write-Host '[OK]   MpCmdRun.exe found'
        Write-Host "       Path    : $candidate"
        Write-Host "       Version : $version"
        return $true
    }

    Write-Host '[WARN] MpCmdRun.exe not found on this device'
    Write-Host '       Microsoft Defender may be missing, disabled, or replaced by third-party AV.'
    Write-Host '       This script does NOT download MpCmdRun.exe: there is no official standalone'
    Write-Host '       download, and a standalone copy cannot run without the Defender platform.'
    Write-Host '       Run this tool on a system with Microsoft Defender enabled.'
    return $false
}

if (Test-DefenderMpCmdRun) { exit 0 }
exit 1
