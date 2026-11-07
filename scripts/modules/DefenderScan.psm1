Set-StrictMode -Version Latest

function Get-DefenderMpCmdRunPath {
    [CmdletBinding()]
    param()

    $platformRoot = Join-Path $env:ProgramData 'Microsoft\Windows Defender\Platform'
    if (Test-Path -LiteralPath $platformRoot) {
        $platformDirectories = Get-ChildItem -LiteralPath $platformRoot -Directory -ErrorAction SilentlyContinue |
            Sort-Object Name -Descending
        foreach ($platformDirectory in $platformDirectories) {
            $candidatePath = Join-Path $platformDirectory.FullName 'MpCmdRun.exe'
            if (Test-Path -LiteralPath $candidatePath -PathType Leaf) {
                return $candidatePath
            }
        }
    }

    $fallbackPath = Join-Path $env:ProgramFiles 'Windows Defender\MpCmdRun.exe'
    if (Test-Path -LiteralPath $fallbackPath -PathType Leaf) {
        return $fallbackPath
    }

    return $null
}

function Get-DefenderAntivirusState {
    [CmdletBinding()]
    param()

    $command = Get-Command -Name Get-MpComputerStatus -ErrorAction SilentlyContinue
    if ($null -eq $command) {
        return [pscustomobject][ordered]@{
            Available = $false
            Reason    = 'Get-MpComputerStatus is unavailable.'
        }
    }

    try {
        $status = Get-MpComputerStatus -ErrorAction Stop
        return [pscustomobject][ordered]@{
            Available                 = $true
            AMServiceEnabled          = [bool]$status.AMServiceEnabled
            AntivirusEnabled          = [bool]$status.AntivirusEnabled
            RealTimeProtectionEnabled = [bool]$status.RealTimeProtectionEnabled
            QuickScanAge              = $status.QuickScanAge
            FullScanAge               = $status.FullScanAge
            AntivirusSignatureVersion = $status.AntivirusSignatureVersion
        }
    }
    catch {
        return [pscustomobject][ordered]@{
            Available = $false
            Reason    = $_.Exception.Message
        }
    }
}

function ConvertTo-DefenderScanType {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][ValidateSet('Default', 'Quick', 'Full', 'Custom')][string]$ScanLevel)

    switch ($ScanLevel) {
        'Default' { return '0' }
        'Quick' { return '1' }
        'Full' { return '2' }
        'Custom' { return '3' }
    }
}

function Get-DefenderScanExitDescription {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][int]$ExitCode)

    switch ($ExitCode) {
        0 { return 'No malware was found, or malware was found and successfully remediated.' }
        2 { return 'Malware was found but not remediated, a user action is required to finish remediation, or the scan errored.' }
        default { return "Scan returned exit code $ExitCode (an HRESULT is returned when -ReturnHR is used)." }
    }
}

function Get-DefenderSignatureUpdateArguments {
    [CmdletBinding()]
    param(
        [ValidateSet('Default', 'UNC', 'MMPC')][string]$Source = 'Default',
        [string]$UncPath
    )

    $arguments = @('-SignatureUpdate')
    switch ($Source) {
        'UNC' {
            if ([string]::IsNullOrWhiteSpace($UncPath)) {
                $arguments += @('-UNC')
            }
            else {
                $arguments += @('-UNC', $UncPath)
            }
        }
        'MMPC' {
            $arguments += @('-MMPC')
        }
    }
    return $arguments
}

function Get-DefenderScanArguments {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][ValidateSet('Default', 'Quick', 'Full', 'Custom')][string]$ScanLevel,
        [string]$CustomPath,
        [switch]$BootSectorScan,
        [int]$CpuThrottling,
        [switch]$DisableRemediation,
        [switch]$ReturnHR,
        [int]$TimeoutDays
    )

    $arguments = @('-Scan', '-ScanType', (ConvertTo-DefenderScanType -ScanLevel $ScanLevel))
    if ($ScanLevel -eq 'Custom') {
        if (-not [string]::IsNullOrWhiteSpace($CustomPath)) {
            $arguments += @('-File', $CustomPath)
        }
        if ($BootSectorScan) {
            $arguments += @('-BootSectorScan')
        }
        if ($DisableRemediation) {
            $arguments += @('-DisableRemediation')
        }
    }
    if ($CpuThrottling -gt 0) {
        $arguments += @('-CpuThrottling', ([string]$CpuThrottling))
    }
    if ($TimeoutDays -gt 0) {
        $arguments += @('-Timeout', ([string]$TimeoutDays))
    }
    if ($ReturnHR) {
        $arguments += @('-ReturnHR')
    }
    return $arguments
}

function Invoke-DefenderCommand {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ExecutablePath,
        [Parameter(Mandatory = $true)][string[]]$Arguments,
        [string]$Operation = 'external command',
        [switch]$NetworkOperation,
        [switch]$SuppressOutputLog
    )

    $watch = [Diagnostics.Stopwatch]::StartNew()
    $component = [System.IO.Path]::GetFileNameWithoutExtension($ExecutablePath)
    $networkLabel = if ($NetworkOperation) { '网络请求/更新开始' } else { '外部操作开始' }
    Write-DefenderLog -Component $component -Message ('{0}：operation={1} executable={2}' -f $networkLabel, $Operation, (Get-DefenderRedactedPath -Path $ExecutablePath))
    $outputBuilder = New-Object System.Text.StringBuilder
    $exitCode = -1
    $executionFailure = ''
    try {
        & $ExecutablePath @Arguments 2>&1 | ForEach-Object {
            $outputLine = [string]$_
            [void]$outputBuilder.AppendLine($outputLine)
            if (-not $SuppressOutputLog -and -not [string]::IsNullOrWhiteSpace($outputLine)) {
                Write-DefenderLog -Component $component -Message ('工具输出：{0}' -f $outputLine.TrimEnd())
            }
        }
        $exitCode = $LASTEXITCODE
    }
    catch {
        $executionFailure = $_.Exception.Message
        [void]$outputBuilder.AppendLine($executionFailure)
        Write-DefenderLog -Level ERROR -Component $component -Message ('外部程序调用异常：{0}' -f $executionFailure)
    }
    $watch.Stop()
    $output = $outputBuilder.ToString().Trim()
    $completionLevel = if ([string]::IsNullOrWhiteSpace($executionFailure)) { 'INFO' } else { 'ERROR' }
    Write-DefenderLog -Level $completionLevel -Component $component -Message ('外部操作结束：operation={0} exit={1} duration={2}s failure={3}' -f $Operation, $exitCode, [math]::Round($watch.Elapsed.TotalSeconds, 2), $executionFailure)
    return [pscustomobject][ordered]@{
        ExitCode = $exitCode
        Output   = $output
    }
}

function Invoke-DefenderAntivirusScan {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][ValidateSet('Default', 'Quick', 'Full', 'Custom')][string]$ScanLevel,
        [string]$CustomPath,
        [switch]$BootSectorScan,
        [int]$CpuThrottling,
        [switch]$DisableRemediation,
        [switch]$ReturnHR,
        [int]$TimeoutDays,
        [switch]$SkipSignatureUpdate,
        [ValidateSet('Default', 'UNC', 'MMPC')][string]$SignatureUpdateSource = 'Default',
        [string]$UncPath
    )

    $mpCmdRunPath = Get-DefenderMpCmdRunPath
    if ([string]::IsNullOrWhiteSpace($mpCmdRunPath)) {
        return New-DefenderResult -Component 'DefenderScan' -Status 'Failure' -Message 'MpCmdRun.exe could not be located.' -Data $null
    }

    if ($ScanLevel -ne 'Custom' -and ($BootSectorScan -or $DisableRemediation)) {
        return New-DefenderResult -Component 'DefenderScan' -Status 'Failure' -Message '-BootSectorScan and -DisableRemediation are only valid for custom scans.' -Data $null
    }
    if ($CpuThrottling -lt 0 -or $CpuThrottling -gt 100) {
        return New-DefenderResult -Component 'DefenderScan' -Status 'Failure' -Message '-CpuThrottling must be between 0 and 100.' -Data $null
    }
    if ($TimeoutDays -lt 0 -or $TimeoutDays -gt 30) {
        return New-DefenderResult -Component 'DefenderScan' -Status 'Failure' -Message '-TimeoutDays must be between 0 and 30.' -Data $null
    }

    if ($ScanLevel -eq 'Custom') {
        if ([string]::IsNullOrWhiteSpace($CustomPath)) {
            return New-DefenderResult -Component 'DefenderScan' -Status 'Failure' -Message 'Custom scans require -CustomPath.' -Data $null
        }
        try {
            $CustomPath = Resolve-DefenderPath -Path $CustomPath -RequireExisting
        }
        catch {
            return New-DefenderResult -Component 'DefenderScan' -Status 'Failure' -Message $_.Exception.Message -Data $null
        }
    }

    if ($SkipSignatureUpdate) {
        Write-DefenderLog -Component 'DefenderScan' -Message '已跳过特征库更新：联合查杀流程已在扫描前完成更新。'
        $signatureUpdate = [pscustomobject]@{ ExitCode = 0; Output = 'Skipped; already updated by the combined scan workflow.' }
    }
    else {
        $signatureUpdate = Invoke-DefenderCommand -ExecutablePath $mpCmdRunPath -Arguments (Get-DefenderSignatureUpdateArguments -Source $SignatureUpdateSource -UncPath $UncPath) -Operation 'Defender signature update' -NetworkOperation
    }
    $scanArguments = Get-DefenderScanArguments -ScanLevel $ScanLevel -CustomPath $CustomPath -BootSectorScan:$BootSectorScan -CpuThrottling $CpuThrottling -DisableRemediation:$DisableRemediation -ReturnHR:$ReturnHR -TimeoutDays $TimeoutDays
    Write-DefenderLog -Component 'DefenderScan' -Message ('扫描开始：level={0} target={1}' -f $ScanLevel, $(if ($ScanLevel -eq 'Custom') { $CustomPath } else { Join-Path $env:SystemDrive '\'}))
    $scan = Invoke-DefenderCommand -ExecutablePath $mpCmdRunPath -Arguments $scanArguments -Operation ('Defender {0} scan' -f $ScanLevel)

    $status = if (($SkipSignatureUpdate -or $signatureUpdate.ExitCode -eq 0) -and $scan.ExitCode -eq 0) { 'Success' } else { 'Partial' }
    $scanAlreadyInProgress = $scan.Output -match '(?i)Another scan already in progress|0x8050111c'
    if ($status -eq 'Success') {
        $message = 'Signature update and Defender scan completed.'
    }
    elseif ($scanAlreadyInProgress) {
        $message = 'Windows Defender already has a scan in progress. Wait for it to finish, then retry; cancel the existing scan explicitly if needed.'
    }
    elseif ($scan.ExitCode -ne 0) {
        $message = 'Defender scan returned exit code {0}; inspect the MpCmdRun output above and Defender Security History.' -f $scan.ExitCode
    }
    else {
        $message = 'Defender signature update returned exit code {0}.' -f $signatureUpdate.ExitCode
    }

    return New-DefenderResult -Component 'DefenderScan' -Status $status -Message $message -Data ([pscustomobject][ordered]@{
        ScanLevel            = $ScanLevel
        CustomPath           = $CustomPath
        BootSectorScan       = [bool]$BootSectorScan
        CpuThrottling        = $CpuThrottling
        DisableRemediation   = [bool]$DisableRemediation
        ReturnHR             = [bool]$ReturnHR
        TimeoutDays          = $TimeoutDays
        SignatureUpdateSource = $SignatureUpdateSource
        MpCmdRunPath         = Get-DefenderRedactedPath -Path $mpCmdRunPath
        SignatureUpdateCode  = if ($SkipSignatureUpdate) { 'Skipped' } else { $signatureUpdate.ExitCode }
        ScanExitCode         = $scan.ExitCode
        ScanExitMeaning      = Get-DefenderScanExitDescription -ExitCode $scan.ExitCode
        ScanAlreadyInProgress = [bool]$scanAlreadyInProgress
        ScanOutput           = $scan.Output
    })
}

function Stop-DefenderAntivirusScan {
    [CmdletBinding()]
    param()

    $mpCmdRunPath = Get-DefenderMpCmdRunPath
    if ([string]::IsNullOrWhiteSpace($mpCmdRunPath)) {
        return New-DefenderResult -Component 'DefenderScan' -Status 'Failure' -Message 'MpCmdRun.exe could not be located.' -Data $null
    }

    $cancel = Invoke-DefenderCommand -ExecutablePath $mpCmdRunPath -Arguments @('-Scan', '-Cancel') -Operation 'Defender scan cancellation'
    $status = if ($cancel.ExitCode -eq 0) { 'Success' } else { 'Partial' }
    $message = if ($status -eq 'Success') { 'Active quick or full scan cancel request completed.' } else { 'Defender cancel request returned a non-zero exit code; no active scan may have been running.' }

    return New-DefenderResult -Component 'DefenderScan' -Status $status -Message $message -Data ([pscustomobject][ordered]@{
        MpCmdRunPath = Get-DefenderRedactedPath -Path $mpCmdRunPath
        CancelCode   = $cancel.ExitCode
    })
}

function Invoke-DefenderSignatureUpdate {
    [CmdletBinding()]
    param(
        [ValidateSet('Default', 'UNC', 'MMPC')][string]$Source = 'Default',
        [string]$UncPath
    )

    $mpCmdRunPath = Get-DefenderMpCmdRunPath
    if ([string]::IsNullOrWhiteSpace($mpCmdRunPath)) {
        return New-DefenderResult -Component 'DefenderUpdate' -Status 'Failure' -Message 'MpCmdRun.exe could not be located.' -Data $null
    }

    $update = Invoke-DefenderCommand -ExecutablePath $mpCmdRunPath -Arguments (Get-DefenderSignatureUpdateArguments -Source $Source -UncPath $UncPath) -Operation 'Defender signature update' -NetworkOperation
    $status = if ($update.ExitCode -eq 0) { 'Success' } else { 'Partial' }
    $message = if ($status -eq 'Success') { 'Windows Defender signature update completed.' } else { "Windows Defender signature update returned exit code $($update.ExitCode)." }

    return New-DefenderResult -Component 'DefenderUpdate' -Status $status -Message $message -Data ([pscustomobject][ordered]@{
        MpCmdRunPath = Get-DefenderRedactedPath -Path $mpCmdRunPath
        Source       = $Source
        UpdateCode   = $update.ExitCode
    })
}

Export-ModuleMember -Function Get-DefenderMpCmdRunPath, Get-DefenderAntivirusState, ConvertTo-DefenderScanType, Get-DefenderScanExitDescription, Get-DefenderSignatureUpdateArguments, Get-DefenderScanArguments, Invoke-DefenderCommand, Invoke-DefenderAntivirusScan, Stop-DefenderAntivirusScan, Invoke-DefenderSignatureUpdate
