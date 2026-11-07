[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('CentralManager', 'Execute')][string]$Role,
    [string]$CentralManager,
    [string]$LogPath,
    [switch]$PlanOnly
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Write-InstallLog {
    param([Parameter(Mandatory)][string]$Message)
    $line = '[{0}] {1}' -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'), $Message
    Write-Output $line
    if ($script:LogPath) { [IO.File]::AppendAllText($script:LogPath, $line + [Environment]::NewLine, [Text.UTF8Encoding]::new($false)) }
}

if (-not [OperatingSystem]::IsWindows()) { throw 'HTCondor 的本安装流程目前仅支持 Windows。' }
if ($PSVersionTable.PSEdition -ne 'Core' -or $PSVersionTable.PSVersion.Major -lt 7) { throw 'HTCondor 安装流程必须由 PowerShell 7 运行。' }
if ($Role -eq 'Execute' -and [string]::IsNullOrWhiteSpace($CentralManager)) { throw '执行节点必须指定主节点主机名或 IP 地址。' }
if ($Role -eq 'CentralManager' -and -not [string]::IsNullOrWhiteSpace($CentralManager)) { throw '主节点安装不应指定其他主节点地址。' }

$logDirectory = Join-Path $env:ProgramData 'AntiDefender\Logs'
$script:LogPath = $LogPath
$downloadRoot = Join-Path ([IO.Path]::GetTempPath()) ('AntiDefender-HTCondor-{0}' -f [guid]::NewGuid().ToString('N'))
$installerName = 'condor-Windows-x64.msi'
$downloadBase = 'https://htcss-downloads.chtc.wisc.edu/tarball/{0}/current' -f 'current'
$installerPath = Join-Path $downloadRoot $installerName
$checksumPath = Join-Path $downloadRoot 'sha256sum.txt'

try {
    $arch = [Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
    if ($arch -ne 'X64') { throw "HTCondor 官方 Windows 安装包仅提供 x64；当前架构为 $arch。" }

    $msiProperties = if ($Role -eq 'CentralManager') {
        @('NEWPOOL=Y', ('POOLNAME={0}' -f $env:COMPUTERNAME), ('POOLHOSTNAME={0}' -f $env:COMPUTERNAME), 'SUBMITJOBS=Y', 'RUNJOBS=N')
    }
    else {
        @('NEWPOOL=N', ('POOLHOSTNAME={0}' -f $CentralManager.Trim()), 'SUBMITJOBS=N', 'RUNJOBS=C', 'VACATEJOBS=Y')
    }

    if ($PlanOnly) {
        [pscustomobject]@{
            Status = 'PlanOnly'
            PowerShell = $PSVersionTable.PSVersion.ToString()
            Architecture = $arch
            Role = $Role
            CentralManager = if ($Role -eq 'CentralManager') { $env:COMPUTERNAME } else { $CentralManager.Trim() }
            Installer = "$downloadBase/$installerName"
            MsiProperties = $msiProperties
        }
        return
    }

    [IO.Directory]::CreateDirectory($logDirectory) | Out-Null
    if ([string]::IsNullOrWhiteSpace($script:LogPath)) {
        $script:LogPath = Join-Path $logDirectory ('HTCondorInstall-{0}.log' -f (Get-Date -Format 'yyyyMMddHHmmssfff'))
    }
    else {
        [IO.Directory]::CreateDirectory((Split-Path -Parent $script:LogPath)) | Out-Null
    }
    $principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
    if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw '安装 HTCondor 需要管理员权限，请重新以管理员身份运行。' }

    [IO.Directory]::CreateDirectory($downloadRoot) | Out-Null
    Write-InstallLog "开始安装；角色=$Role；架构=$arch；PowerShell=$($PSVersionTable.PSVersion)"
    Invoke-WebRequest -Uri "$downloadBase/sha256sum.txt" -OutFile $checksumPath -ErrorAction Stop
    $checksumText = [IO.File]::ReadAllText($checksumPath)
    $suffix = [regex]::Escape($installerName -replace '^condor-', '')
    $checksumMatch = [regex]::Match($checksumText, '(?im)^\s*(?<hash>[0-9a-f]{64})\s+\*?(?:\.\/)?[^\r\n]*-' + $suffix + '\s*$')
    if (-not $checksumMatch.Success) { throw 'HTCondor 官方 SHA-256 清单中没有 Windows 安装包条目。' }
    $expectedHash = $checksumMatch.Groups['hash'].Value.ToUpperInvariant()
    Invoke-WebRequest -Uri "$downloadBase/$installerName" -OutFile $installerPath -ErrorAction Stop
    $actualHash = (Get-FileHash -LiteralPath $installerPath -Algorithm SHA256).Hash.ToUpperInvariant()
    if ($actualHash -ne $expectedHash) { throw 'HTCondor 安装包 SHA-256 校验失败。' }
    Write-InstallLog "已下载并验证官方安装包：SHA256=$actualHash"

    $msiLogPath = Join-Path $logDirectory ('HTCondor-MSI-{0}.log' -f (Get-Date -Format 'yyyyMMddHHmmssfff'))
    $startInfo = [Diagnostics.ProcessStartInfo]::new((Join-Path $env:SystemRoot 'System32\msiexec.exe'))
    $startInfo.UseShellExecute = $false
    foreach ($argument in @('/i', $installerPath, '/l*v', $msiLogPath) + $msiProperties) { $startInfo.ArgumentList.Add([string]$argument) }
    Write-InstallLog "启动 MSI 安装；角色=$Role；详细日志=$msiLogPath"
    $process = [Diagnostics.Process]::Start($startInfo)
    if (-not $process) { throw '无法启动 HTCondor MSI 安装程序。' }
    try { $process.WaitForExit(); $exitCode = $process.ExitCode }
    finally { $process.Dispose() }
    if ($exitCode -notin @(0, 3010, 1641)) { throw "HTCondor MSI 安装失败，退出代码 $exitCode；日志：$msiLogPath" }
    Write-InstallLog "HTCondor 安装完成；退出代码=$exitCode；角色=$Role"
    [pscustomobject]@{ Status = 'Success'; Role = $Role; ExitCode = $exitCode; LogPath = $script:LogPath; MsiLogPath = $msiLogPath }
}
catch {
    Write-InstallLog "安装失败：$($_.Exception.Message)"
    throw
}
finally {
    if (Test-Path -LiteralPath $downloadRoot -PathType Container) { Remove-Item -LiteralPath $downloadRoot -Recurse -Force -ErrorAction SilentlyContinue }
}
