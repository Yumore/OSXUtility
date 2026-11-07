Set-StrictMode -Version Latest

function Write-SoftwareUpdateStoreLog {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$LogPath,
        [Parameter(Mandatory = $true)][string]$Message,
        [ValidateSet('INFO', 'WARN', 'ERROR')][string]$Level = 'INFO'
    )

    $line = '{0} [{1}] {2}' -f (Get-Date -Format 'yyyy年MM月dd日 HH:mm:ss.fff'), $Level, $Message
    Write-Host $line
    [IO.File]::AppendAllText([IO.Path]::GetFullPath($LogPath), $line + [Environment]::NewLine, (New-Object System.Text.UTF8Encoding($false)))
}

function Ensure-SoftwareUpdateStoreRegistration {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$LogPath)

    $storePolicyPaths = @(
        'HKLM:\SOFTWARE\Policies\Microsoft\WindowsStore',
        'HKCU:\SOFTWARE\Policies\Microsoft\WindowsStore'
    )
    foreach ($policyPath in $storePolicyPaths) {
        $storePolicy = Get-ItemProperty -LiteralPath $policyPath -Name 'RemoveWindowsStore' -ErrorAction SilentlyContinue
        if ($null -ne $storePolicy -and [int]$storePolicy.RemoveWindowsStore -eq 1) {
            Write-SoftwareUpdateStoreLog -LogPath $LogPath -Message ("检测到 Store 访问限制策略：{0}\RemoveWindowsStore=1；不会尝试绕过策略，所选引擎仍会继续，之后尝试 Store CLI 与随包 WinGet msstore 回退。" -f $policyPath) -Level 'WARN'
        }
    }

    $currentUserPackage = $null
    try {
        $currentUserPackage = Get-AppxPackage -Name 'Microsoft.WindowsStore' -ErrorAction Stop |
            Sort-Object Version -Descending |
            Select-Object -First 1
    }
    catch {
        Write-SoftwareUpdateStoreLog -LogPath $LogPath -Message ("查询当前用户 Microsoft Store 注册状态失败：{0}" -f $_.Exception.Message) -Level 'WARN'
    }

    if ($null -ne $currentUserPackage) {
        Write-SoftwareUpdateStoreLog -LogPath $LogPath -Message ("当前用户 Microsoft Store 已注册：version={0}" -f $currentUserPackage.Version)
        return [pscustomobject]@{ Registered = $true; ReRegistered = $false; PackagePresent = $true }
    }

    $machinePackages = @()
    $allUsersQuerySucceeded = $true
    try {
        $machinePackages = @(Get-AppxPackage -Name 'Microsoft.WindowsStore' -AllUsers -ErrorAction Stop |
            Sort-Object Version -Descending)
    }
    catch {
        $allUsersQuerySucceeded = $false
        Write-SoftwareUpdateStoreLog -LogPath $LogPath -Message ("查询设备上的 Microsoft Store 包失败：{0}" -f $_.Exception.Message) -Level 'WARN'
    }

    if (-not $allUsersQuerySucceeded) {
        Write-SoftwareUpdateStoreLog -LogPath $LogPath -Message '无法确认 Microsoft Store 包是否仍保留在设备上；不执行静默安装或重新注册，所选引擎仍会继续，之后尝试 Store CLI 与随包 WinGet msstore 回退。' -Level 'WARN'
        return [pscustomobject]@{ Registered = $false; ReRegistered = $false; PackagePresent = $null }
    }

    if ($machinePackages.Count -eq 0) {
        Write-SoftwareUpdateStoreLog -LogPath $LogPath -Message '设备上未发现 Microsoft Store 包。微软不支持完全卸载 Store；不尝试静默安装，所选引擎仍会继续，随后尝试随包 WinGet msstore 回退。' -Level 'WARN'
        return [pscustomobject]@{ Registered = $false; ReRegistered = $false; PackagePresent = $false }
    }

    Write-SoftwareUpdateStoreLog -LogPath $LogPath -Message 'Microsoft Store 包存在，但未注册到当前用户；尝试按 Microsoft 支持的方式为当前用户重新注册。' -Level 'WARN'
    try {
        Add-AppxPackage -RegisterByFamilyName -MainPackage 'Microsoft.WindowsStore_8wekyb3d8bbwe' -ErrorAction Stop
        $registeredPackage = Get-AppxPackage -Name 'Microsoft.WindowsStore' -ErrorAction Stop |
            Sort-Object Version -Descending |
            Select-Object -First 1
        if ($null -eq $registeredPackage) {
            throw '重新注册命令完成后仍未查询到当前用户的 Microsoft Store 包。'
        }
        Write-SoftwareUpdateStoreLog -LogPath $LogPath -Message ("Microsoft Store 已为当前用户重新注册：version={0}" -f $registeredPackage.Version)
        return [pscustomobject]@{ Registered = $true; ReRegistered = $true; PackagePresent = $true }
    }
    catch {
        Write-SoftwareUpdateStoreLog -LogPath $LogPath -Message ("Microsoft Store 重新注册失败：{0}；继续所选引擎更新，之后尝试随包 WinGet msstore 回退。" -f $_.Exception.Message) -Level 'WARN'
        return [pscustomobject]@{ Registered = $false; ReRegistered = $false; PackagePresent = $true }
    }
}

Export-ModuleMember -Function Ensure-SoftwareUpdateStoreRegistration
