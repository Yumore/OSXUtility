[CmdletBinding()]
param(
    [Parameter(ValueFromRemainingArguments = $true)][string[]]$Arguments
)

$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSEdition -ne 'Core' -or $PSVersionTable.PSVersion.Major -lt 7) {
    throw 'Win11Debloat must be launched with PowerShell 7.'
}
$script:Utf8Encoding = New-Object System.Text.UTF8Encoding($false)
try { [Console]::OutputEncoding = $script:Utf8Encoding } catch { }
try { $OutputEncoding = $script:Utf8Encoding } catch { }
$scriptPath = Join-Path $PSScriptRoot 'Win11Debloat.ps1'
$logDirectory = Join-Path $PSScriptRoot 'Logs'
$logPath = Join-Path $logDirectory 'Win11Debloat-Run.log'
New-Item -ItemType Directory -Path $logDirectory -Force | Out-Null
$hostPath = [Diagnostics.Process]::GetCurrentProcess().MainModule.FileName
$line = '{0} [INFO] Launching Win11Debloat with {1}' -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss.fff'), $hostPath
[IO.File]::AppendAllText($logPath, $line + [Environment]::NewLine, (New-Object System.Text.UTF8Encoding($false)))

if (-not (Test-Path -LiteralPath $scriptPath -PathType Leaf)) {
    throw "Win11Debloat script not found: $scriptPath"
}

$principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    & $scriptPath @Arguments
    exit $LASTEXITCODE
}

$argumentList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $scriptPath) + $Arguments
try {
    $process = Start-Process -FilePath $hostPath -ArgumentList $argumentList -Verb RunAs -Wait -PassThru -ErrorAction Stop
    exit $process.ExitCode
}
catch {
    $errorLine = '{0} [ERROR] {1}' -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss.fff'), $_.Exception.Message
    [IO.File]::AppendAllText($logPath, $errorLine + [Environment]::NewLine, (New-Object System.Text.UTF8Encoding($false)))
    throw
}
