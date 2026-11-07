Set-StrictMode -Version Latest

# 移植自 BaguetteAV (https://github.com/baguette168/BaguetteAV, MIT License)
# RootkitDetector.cpp 的 5 项检测逻辑以 PowerShell 重新实现。

function Test-DefenderSuspiciousPath {
    [CmdletBinding()]
    param([AllowNull()][string]$Path)

    if ([string]::IsNullOrWhiteSpace($Path)) {
        return $false
    }
    $lower = $Path.ToLowerInvariant()
    return ($lower -match '\\temp\\') -or ($lower -match '\\appdata\\local\\temp')
}

function Test-DefenderSuspiciousStartupValue {
    [CmdletBinding()]
    param([AllowNull()][string]$Value)

    if ([string]::IsNullOrWhiteSpace($Value)) {
        return $false
    }
    $lower = $Value.ToLowerInvariant()
    return ($lower -match '\\temp\\') -or ($lower -match '\\appdata\\local\\temp') -or ($lower -match '\.tmp')
}

function Test-DefenderHostsHijackLine {
    [CmdletBinding()]
    param(
        [AllowNull()][string]$Line,
        [string[]]$CommonDomains = @('google.com', 'facebook.com', 'microsoft.com', 'windowsupdate.com', 'kaspersky.com', 'avast.com', 'norton.com', 'mcafee.com', 'malwarebytes.com')
    )

    if ([string]::IsNullOrWhiteSpace($Line)) {
        return $false
    }
    if ($Line.TrimStart().StartsWith('#')) {
        return $false
    }

    $lower = $Line.ToLowerInvariant()
    $resolvesLocal = ($lower -match '127\.0\.0\.1') -or ($lower -match '::1') -or ($lower -match '0\.0\.0\.0')
    if ($resolvesLocal) {
        return $false
    }

    foreach ($domain in $CommonDomains) {
        if ($lower.Contains($domain)) {
            return $true
        }
    }
    return $false
}

function Test-DefenderSuspiciousDriverName {
    [CmdletBinding()]
    param([AllowNull()][string]$Name)

    if ([string]::IsNullOrWhiteSpace($Name)) {
        return $false
    }
    $lower = $Name.ToLowerInvariant()
    return ($lower -match 'hide') -or ($lower -match 'hook') -or ($lower -match 'stealth') -or ($lower -match 'rootkit')
}

function Get-DefenderHiddenProcesses {
    [CmdletBinding()]
    param()

    # 来源1: .NET (Windows 上基于 Toolhelp32 快照)
    $dotNetPids = @{}
    foreach ($process in @([System.Diagnostics.Process]::GetProcesses())) {
        try {
            $dotNetPids[[int]$process.Id] = $true
        }
        catch {
            continue
        }
    }

    # 来源2: WMI/CIM (独立的枚举路径)
    $cimPids = @{}
    foreach ($process in @(Get-CimInstance -ClassName Win32_Process -ErrorAction SilentlyContinue)) {
        $cimPids[[int]$process.ProcessId] = $true
    }

    $hiddenCandidates = @()
    foreach ($processId in $cimPids.Keys) {
        if (-not $dotNetPids.ContainsKey($processId)) {
            $hiddenCandidates += $processId
        }
    }

    # 二次核对，降低进程启停竞争造成的误报
    if ($hiddenCandidates.Count -gt 0) {
        $secondPass = @{}
        foreach ($process in @([System.Diagnostics.Process]::GetProcesses())) {
            try {
                $secondPass[[int]$process.Id] = $true
            }
            catch {
                continue
            }
        }
        $hiddenCandidates = @($hiddenCandidates | Where-Object { -not $secondPass.ContainsKey($_) })
    }

    $findings = @()
    foreach ($processId in $hiddenCandidates) {
        $findings += [pscustomobject][ordered]@{
            Type        = '隐藏进程'
            Name        = "PID: $processId"
            Description = '该进程出现在 WMI 枚举中，但未出现在 .NET/Toolhelp32 枚举中'
            RiskLevel   = 3
        }
    }

    return [pscustomobject][ordered]@{
        Check              = '隐藏进程检测'
        DotNetProcessCount = $dotNetPids.Count
        CimProcessCount    = $cimPids.Count
        Findings           = $findings
    }
}

function Get-DefenderSuspiciousServices {
    [CmdletBinding()]
    param()

    $findings = @()
    $serviceCount = 0
    foreach ($service in @(Get-CimInstance -ClassName Win32_Service -ErrorAction SilentlyContinue)) {
        $serviceCount++
        $serviceName = [string]$service.Name
        $servicePath = [string]$service.PathName
        if (Test-DefenderSuspiciousPath -Path $servicePath) {
            $findings += [pscustomobject][ordered]@{
                Type        = '可疑服务'
                Name        = $serviceName
                Description = "服务路径位于可疑位置: $servicePath"
                RiskLevel   = 2
            }
        }
    }

    return [pscustomobject][ordered]@{
        Check        = '可疑服务检测'
        ScannedCount = $serviceCount
        Findings     = $findings
    }
}

function Get-DefenderSuspiciousStartupItems {
    [CmdletBinding()]
    param()

    $findings = @()
    $itemCount = 0
    $startupKeys = @(
        'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run',
        'HKLM:\Software\Microsoft\Windows\CurrentVersion\Run',
        'HKCU:\Software\Microsoft\Windows\CurrentVersion\RunOnce',
        'HKLM:\Software\Microsoft\Windows\CurrentVersion\RunOnce'
    )

    foreach ($startupKey in $startupKeys) {
        $key = Get-Item -LiteralPath $startupKey -ErrorAction SilentlyContinue
        if ($null -eq $key) {
            continue
        }
        foreach ($valueName in @($key.GetValueNames())) {
            $itemCount++
            $valueData = [string]$key.GetValue($valueName)
            if (Test-DefenderSuspiciousStartupValue -Value $valueData) {
                $findings += [pscustomobject][ordered]@{
                    Type        = '可疑启动项'
                    Name        = $valueName
                    Description = "$startupKey : $valueData"
                    RiskLevel   = 2
                }
            }
        }
    }

    return [pscustomobject][ordered]@{
        Check        = '启动项检测'
        ScannedCount = $itemCount
        Findings     = $findings
    }
}

function Get-DefenderHostsHijacks {
    [CmdletBinding()]
    param()

    $findings = @()
    $lineCount = 0
    $hostsPath = Join-Path $env:SystemRoot 'System32\drivers\etc\hosts'
    if (-not (Test-Path -LiteralPath $hostsPath -PathType Leaf)) {
        return [pscustomobject][ordered]@{
            Check        = 'Hosts 文件检测'
            HostsPath    = $hostsPath
            Available    = $false
            ScannedCount = 0
            Findings     = $findings
        }
    }

    foreach ($line in @(Get-Content -LiteralPath $hostsPath -ErrorAction SilentlyContinue)) {
        $lineCount++
        if (Test-DefenderHostsHijackLine -Line $line) {
            $findings += [pscustomobject][ordered]@{
                Type        = 'Hosts 劫持'
                Name        = $line
                Description = 'Hosts 文件中的可疑条目'
                RiskLevel   = 3
            }
        }
    }

    return [pscustomobject][ordered]@{
        Check        = 'Hosts 文件检测'
        HostsPath    = $hostsPath
        Available    = $true
        ScannedCount = $lineCount
        Findings     = $findings
    }
}

function Get-DefenderSuspiciousDrivers {
    [CmdletBinding()]
    param()

    $findings = @()
    $driverCount = 0
    foreach ($driver in @(Get-CimInstance -ClassName Win32_SystemDriver -ErrorAction SilentlyContinue)) {
        if ([string]$driver.State -ne 'Running') {
            continue
        }
        $driverCount++
        $driverLeaf = [System.IO.Path]::GetFileName([string]$driver.PathName)
        if (Test-DefenderSuspiciousDriverName -Name $driverLeaf) {
            $findings += [pscustomobject][ordered]@{
                Type        = '可疑驱动'
                Name        = $driverLeaf
                Description = "驱动名称包含可疑关键词: $driverLeaf"
                RiskLevel   = 3
            }
        }
    }

    return [pscustomobject][ordered]@{
        Check        = '可疑驱动检测'
        ScannedCount = $driverCount
        Findings     = $findings
    }
}

function Invoke-DefenderRootkitDetection {
    [CmdletBinding()]
    param()

    $checks = @()
    $checkFunctions = @(
        'Get-DefenderHiddenProcesses',
        'Get-DefenderSuspiciousServices',
        'Get-DefenderSuspiciousStartupItems',
        'Get-DefenderHostsHijacks',
        'Get-DefenderSuspiciousDrivers'
    )
    foreach ($checkFunction in $checkFunctions) {
        Write-DefenderLog -Component 'RootkitDetect' -Message ('开始检测步骤：{0}' -f $checkFunction)
        $check = & $checkFunction
        $checks += $check
        Write-DefenderLog -Component 'RootkitDetect' -Message ('检测步骤完成：{0} findings={1}' -f $check.Check, @($check.Findings).Count)
        foreach ($finding in @($check.Findings)) {
            Write-DefenderLog -Level WARN -Component 'RootkitDetect' -Message ('发现可疑项：type={0} name={1} details={2}' -f $finding.Type, $finding.Name, $finding.Description)
        }
    }

    $totalFindings = 0
    foreach ($check in $checks) {
        $totalFindings += @($check.Findings).Count
    }

    $status = if ($totalFindings -gt 0) { 'Partial' } else { 'Success' }
    $message = if ($totalFindings -gt 0) { "Rootkit detection found $totalFindings suspicious item(s)." } else { 'Rootkit detection completed; no suspicious items found.' }

    return New-DefenderResult -Component 'RootkitDetect' -Status $status -Message $message -Data ([pscustomobject][ordered]@{
        TotalFindings = $totalFindings
        Checks        = $checks
    })
}

Export-ModuleMember -Function Test-DefenderSuspiciousPath, Test-DefenderSuspiciousStartupValue, Test-DefenderHostsHijackLine, Test-DefenderSuspiciousDriverName, Get-DefenderHiddenProcesses, Get-DefenderSuspiciousServices, Get-DefenderSuspiciousStartupItems, Get-DefenderHostsHijacks, Get-DefenderSuspiciousDrivers, Invoke-DefenderRootkitDetection
