[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$LogPath,
    [Parameter(Mandatory = $true)][string]$ChocolateyPath
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSEdition -ne 'Core' -or $PSVersionTable.PSVersion.Major -lt 7) {
    throw 'Chocolatey updates must run in PowerShell 7.'
}
$script:Utf8Encoding = New-Object System.Text.UTF8Encoding($false)
try { [Console]::OutputEncoding = $script:Utf8Encoding } catch { }
try { $OutputEncoding = $script:Utf8Encoding } catch { }
$script:LogPath = [System.IO.Path]::GetFullPath($LogPath)

function Write-ChocolateyUpdateLog {
    param(
        [Parameter(Mandatory = $true)][string]$Message,
        [ValidateSet('INFO', 'WARN', 'ERROR')][string]$Level = 'INFO'
    )

    $line = '{0} [{1}] {2}' -f (Get-Date -Format 'yyyy年MM月dd日 HH:mm:ss.fff'), $Level, $Message
    Write-Host $line
    [IO.File]::AppendAllText($script:LogPath, $line + [Environment]::NewLine, $script:Utf8Encoding)
}

function Invoke-ChocolateyUpdateCommand {
    param(
        [Parameter(Mandatory = $true)][string]$Executable,
        [Parameter(Mandatory = $true)][string[]]$Arguments
    )

    Write-ChocolateyUpdateLog ("执行命令：{0} {1}" -f $Executable, ($Arguments -join ' '))
    $output = @(& $Executable @Arguments 2>&1)
    $commandExitCode = $LASTEXITCODE
    foreach ($line in $output) {
        $text = [string]$line
        Write-Host $text
        [IO.File]::AppendAllText($script:LogPath, $text + [Environment]::NewLine, $script:Utf8Encoding)
    }
    return [pscustomobject]@{ ExitCode = [int]$commandExitCode; Output = $output }
}

$logDirectory = Split-Path -Parent $script:LogPath
New-Item -ItemType Directory -Path $logDirectory -Force | Out-Null
$engineSucceeded = $false
$storeSucceeded = $false
try {
    try {
        Import-Module -Name (Join-Path $PSScriptRoot 'modules\SoftwareUpdateStore.psm1') -Force -ErrorAction Stop
        $null = Ensure-SoftwareUpdateStoreRegistration -LogPath $script:LogPath
    }
    catch {
        Write-ChocolateyUpdateLog ("Microsoft Store 预检失败；不阻止 Chocolatey 更新：{0}" -f $_.Exception.Message) 'WARN'
    }

    try {
        if (-not (Test-Path -LiteralPath $ChocolateyPath -PathType Leaf)) {
            throw ("Chocolatey CLI 不存在：{0}" -f $ChocolateyPath)
        }

        $version = @(& $ChocolateyPath '--version' 2>&1)
        if ($LASTEXITCODE -ne 0 -or $version.Count -eq 0) {
            throw 'Chocolatey CLI 版本探测失败。'
        }
        Write-ChocolateyUpdateLog ("Chocolatey CLI version={0}" -f (($version | ForEach-Object { [string]$_ }) -join ' '))

        $inventory = Invoke-ChocolateyUpdateCommand -Executable $ChocolateyPath -Arguments @('outdated', '--limit-output', '--no-progress')
        if ($inventory.ExitCode -notin @(0, 2)) {
            throw "Chocolatey outdated inventory returned exit code $($inventory.ExitCode)."
        }
        if ($inventory.ExitCode -eq 2) {
            Write-ChocolateyUpdateLog 'Chocolatey reported outdated packages; continuing with the explicitly confirmed upgrade.'
        }

        $upgrade = Invoke-ChocolateyUpdateCommand -Executable $ChocolateyPath -Arguments @('upgrade', 'all', '--yes', '--limit-output', '--no-progress')
        if ($upgrade.ExitCode -notin @(0, 1605, 1614, 1641, 3010)) {
            throw "Chocolatey upgrade failed; exit code $($upgrade.ExitCode)."
        }

        if ($upgrade.ExitCode -in @(1641, 3010)) {
            Write-ChocolateyUpdateLog ("Chocolatey upgrade completed; a restart may be required (exit={0})." -f $upgrade.ExitCode) 'WARN'
        }
        else {
            Write-ChocolateyUpdateLog ("Chocolatey upgrade completed; exit={0}." -f $upgrade.ExitCode)
        }
        $engineSucceeded = $true
    }
    catch {
        Write-ChocolateyUpdateLog ("Chocolatey upgrade failed: {0}" -f $_.Exception.Message) 'ERROR'
    }

    $storeUpdateScript = Join-Path $PSScriptRoot 'UpdateInstalledSoftware.ps1'
    if (-not (Test-Path -LiteralPath $storeUpdateScript -PathType Leaf)) {
        throw ("Microsoft Store 更新脚本不存在：{0}" -f $storeUpdateScript)
    }
    $powerShellPath = Join-Path $PSHOME 'pwsh.exe'
    if (-not (Test-Path -LiteralPath $powerShellPath -PathType Leaf)) {
        throw ("当前 PowerShell 7 可执行文件不存在：{0}" -f $powerShellPath)
    }

    Write-ChocolateyUpdateLog 'Chocolatey 阶段结束，开始调用 Microsoft Store CLI 更新 Store 应用。'
    & $powerShellPath -NoLogo -NoProfile -ExecutionPolicy Bypass -File $storeUpdateScript -LogPath $script:LogPath -RuntimePrepared -StoreOnly -StorePrepared
    $storeExitCode = $LASTEXITCODE
    if ($storeExitCode -eq 0) {
        $storeSucceeded = $true
    }
    else {
        Write-ChocolateyUpdateLog ("Microsoft Store 更新阶段失败或部分失败；exit={0}" -f $storeExitCode) 'WARN'
    }
}
catch {
    Write-ChocolateyUpdateLog ("Microsoft Store 更新流程启动失败：{0}" -f $_.Exception.Message) 'ERROR'
}

if ($engineSucceeded -and $storeSucceeded) {
    Write-ChocolateyUpdateLog '更新汇总：Chocolatey 与 Microsoft Store 应用更新阶段均成功。'
    exit 0
}
if ($engineSucceeded -or $storeSucceeded) {
    Write-ChocolateyUpdateLog '更新汇总：部分成功；Chocolatey 与 Microsoft Store 至少一个阶段失败或不可用。' 'WARN'
    exit 2
}
Write-ChocolateyUpdateLog '更新汇总：Chocolatey 与 Microsoft Store 更新阶段均失败或不可用。' 'ERROR'
exit 1
