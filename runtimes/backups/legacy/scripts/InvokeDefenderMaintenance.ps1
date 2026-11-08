[CmdletBinding()]
param(
    [ValidateSet('Audit', 'Scan', 'ClamScan', 'CombinedScan', 'HighResourceProcessCheck', 'RootkitDetect', 'DefenderManage', 'PrepareMigration', 'ApplyMigration', 'SoftwareMove', 'DataMigration', 'Clean', 'PrepareWin11Upgrade', 'ApplyWin11UpgradeCompatibility', 'RevertWin11UpgradeCompatibility', 'UpdateDefinitions', 'PrepareReleaseAssets', 'RegisterAutoUpdate', 'UnregisterAutoUpdate')]
    [string]$Mode = 'Audit',

    [ValidateSet('Default', 'Quick', 'Full', 'Custom')]
    [string]$ScanLevel = 'Quick',

    [string]$CustomPath,

    [ValidateSet('UpdateThenScan', 'LocalScan')]
    [string]$CombinedScanUpdatePolicy = 'UpdateThenScan',

    [switch]$BootSectorScan,

    [int]$CpuThrottling,

    [switch]$DisableRemediation,

    [switch]$ReturnHR,

    [int]$TimeoutDays,

    [ValidateSet('Default', 'UNC', 'MMPC')]
    [string]$SignatureUpdateSource = 'Default',

    [string]$UncPath,

    [switch]$CancelScan,

    [ValidateSet('CheckExclusion', 'ValidateMapsConnection', 'TrustCheck', 'ListDynamicSignatures', 'ListCustomAsr', 'DisplayEcsConnection', 'ListQuarantine', 'Osca', 'CollectDiagnostics', 'RestoreQuarantine', 'RemoveDefinitions', 'EnableAntivirus')]
    [string]$DefenderCommand,

    [string]$TargetPath,

    [string]$TargetDrive,

    [string]$ThreatName,

    [string]$RestoreLocation,

    [switch]$RestoreAll,

    [ValidateSet('All', 'DynamicSignatures', 'Engine')]
    [string]$DefinitionAction,

    [switch]$DlpTrace,

    [string]$SupportLogLocation,

    [switch]$Apply,

    [string]$ConfirmationPhrase,

    [switch]$EmptyRecycleBin,

    [string]$ConfigDirectory,

    [int]$WaitTimeoutSeconds,

    [string]$Win11UpgradeRunId,

    [string]$CancelFile
)

Set-StrictMode -Version Latest
if ($PSVersionTable.PSEdition -ne 'Core' -or $PSVersionTable.PSVersion.Major -lt 7) {
    throw 'AntiDefender maintenance engine must run in PowerShell 7.'
}
$script:Utf8Encoding = New-Object System.Text.UTF8Encoding($false)
try { [Console]::OutputEncoding = $script:Utf8Encoding } catch { }
try { $OutputEncoding = $script:Utf8Encoding } catch { }
function Get-DefenderRuntimeToolRoot {
    [CmdletBinding()]
    param()

    if (-not [string]::IsNullOrWhiteSpace($env:ANTI_DEFENDER_PROJECT_ROOT)) {
        return [IO.Path]::GetFullPath($env:ANTI_DEFENDER_PROJECT_ROOT)
    }

    $processPath = [Diagnostics.Process]::GetCurrentProcess().MainModule.FileName
    if (-not [string]::IsNullOrWhiteSpace($processPath) -and
        $processPath -notmatch '(?i)(^|\\)(powershell|powershell_ise|pwsh)\.exe$') {
        $binaryDirectory = Split-Path -Parent $processPath
        if ([IO.Path]::GetFileName($binaryDirectory) -ieq 'runtimes') {
            return (Split-Path -Parent $binaryDirectory)
        }
        return $binaryDirectory
    }

    if (-not [string]::IsNullOrWhiteSpace($PSScriptRoot) -and
        [IO.Path]::GetFileName($PSScriptRoot) -ieq 'scripts') {
        return [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
    }

    return $PSScriptRoot
}

function Get-DefenderDriveSummary {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Root)

    $drive = New-Object System.IO.DriveInfo($Root)
    return [pscustomobject][ordered]@{
        Root          = $drive.Name
        TotalBytes    = [Int64]$drive.TotalSize
        AvailableBytes = [Int64]$drive.AvailableFreeSpace
    }
}

function Assert-DefenderModeArguments {
    [CmdletBinding()]
    param()

    if ($Mode -notin @('Scan', 'ClamScan', 'CombinedScan') -and -not [string]::IsNullOrWhiteSpace($CustomPath)) {
        throw '-CustomPath is only valid for Scan (Custom level), ClamScan or CombinedScan modes.'
    }
    if ($Mode -notin @('Scan', 'ClamScan', 'CombinedScan') -and $ScanLevel -ne 'Quick') {
        throw '-ScanLevel can only be changed when -Mode Scan, ClamScan or CombinedScan is used.'
    }
    if ($Mode -eq 'CombinedScan') {
        if ($ScanLevel -eq 'Custom' -and [string]::IsNullOrWhiteSpace($CustomPath)) {
            throw '-Mode CombinedScan -ScanLevel Custom requires -CustomPath.'
        }
        if ($ScanLevel -ne 'Custom' -and -not [string]::IsNullOrWhiteSpace($CustomPath)) {
            throw '-CustomPath requires -ScanLevel Custom.'
        }
    }
    if ($Mode -ne 'CombinedScan' -and $CombinedScanUpdatePolicy -ne 'UpdateThenScan') {
        throw '-CombinedScanUpdatePolicy is only valid for CombinedScan mode.'
    }
    if (-not [string]::IsNullOrWhiteSpace($CancelFile) -and $Mode -ne 'HighResourceProcessCheck') {
        throw '-CancelFile is only valid for HighResourceProcessCheck mode.'
    }
    if (-not [string]::IsNullOrWhiteSpace($TargetDrive) -and $Mode -notin @('DataMigration', 'SoftwareMove')) {
        throw '-TargetDrive is only valid for DataMigration or SoftwareMove mode.'
    }
    if ($Mode -eq 'Scan') {
        if ($ScanLevel -eq 'Custom' -and [string]::IsNullOrWhiteSpace($CustomPath)) {
            throw '-Mode Scan -ScanLevel Custom requires -CustomPath.'
        }
        if ($ScanLevel -ne 'Custom' -and -not [string]::IsNullOrWhiteSpace($CustomPath)) {
            throw '-CustomPath requires -ScanLevel Custom.'
        }
    }
    if ($Mode -eq 'ClamScan') {
        if ($ScanLevel -eq 'Custom' -and [string]::IsNullOrWhiteSpace($CustomPath)) {
            throw '-Mode ClamScan -ScanLevel Custom requires -CustomPath.'
        }
        if ($ScanLevel -eq 'Full' -and -not [string]::IsNullOrWhiteSpace($CustomPath)) {
            throw '-Mode ClamScan -ScanLevel Full cannot be combined with -CustomPath.'
        }
    }

    if ($Mode -ne 'Scan') {
        if ($BootSectorScan) { throw '-BootSectorScan is only valid for Scan mode.' }
        if ($DisableRemediation) { throw '-DisableRemediation is only valid for Scan mode.' }
        if ($ReturnHR) { throw '-ReturnHR is only valid for Scan mode.' }
        if ($CancelScan) { throw '-CancelScan is only valid for Scan mode.' }
        if ($CpuThrottling -ne 0) { throw '-CpuThrottling is only valid for Scan mode.' }
        if ($TimeoutDays -ne 0) { throw '-TimeoutDays is only valid for Scan mode.' }
        if ($SignatureUpdateSource -ne 'Default') { throw '-SignatureUpdateSource is only valid for Scan mode.' }
        if (-not [string]::IsNullOrWhiteSpace($UncPath)) { throw '-UncPath is only valid for Scan mode.' }
    }

    if ($Mode -eq 'Scan') {
        if ($BootSectorScan -and $ScanLevel -ne 'Custom') { throw '-BootSectorScan requires -ScanLevel Custom.' }
        if ($DisableRemediation -and $ScanLevel -ne 'Custom') { throw '-DisableRemediation requires -ScanLevel Custom.' }
        if ($CpuThrottling -lt 0 -or $CpuThrottling -gt 100) { throw '-CpuThrottling must be between 0 and 100.' }
        if ($TimeoutDays -lt 0 -or $TimeoutDays -gt 30) { throw '-TimeoutDays must be between 0 and 30.' }
        if (-not [string]::IsNullOrWhiteSpace($UncPath) -and $SignatureUpdateSource -ne 'UNC') { throw '-UncPath requires -SignatureUpdateSource UNC.' }
        if ($CancelScan -and ($ScanLevel -ne 'Quick' -or $BootSectorScan -or $DisableRemediation -or $ReturnHR -or $CpuThrottling -ne 0 -or $TimeoutDays -ne 0 -or -not [string]::IsNullOrWhiteSpace($CustomPath))) {
            throw '-CancelScan cannot be combined with other scan options.'
        }
    }

    if ($Mode -ne 'DefenderManage') {
        if (-not [string]::IsNullOrWhiteSpace($DefenderCommand)) { throw '-DefenderCommand is only valid for DefenderManage mode.' }
        if (-not [string]::IsNullOrWhiteSpace($TargetPath)) { throw '-TargetPath is only valid for DefenderManage mode.' }
        if (-not [string]::IsNullOrWhiteSpace($ThreatName)) { throw '-ThreatName is only valid for DefenderManage mode.' }
        if (-not [string]::IsNullOrWhiteSpace($RestoreLocation)) { throw '-RestoreLocation is only valid for DefenderManage mode.' }
        if ($RestoreAll) { throw '-RestoreAll is only valid for DefenderManage mode.' }
        if (-not [string]::IsNullOrWhiteSpace($DefinitionAction)) { throw '-DefinitionAction is only valid for DefenderManage mode.' }
        if ($DlpTrace) { throw '-DlpTrace is only valid for DefenderManage mode.' }
        if (-not [string]::IsNullOrWhiteSpace($SupportLogLocation)) { throw '-SupportLogLocation is only valid for DefenderManage mode.' }
    }

    if ($Mode -eq 'DefenderManage') {
        if ([string]::IsNullOrWhiteSpace($DefenderCommand)) { throw '-DefenderCommand is required for DefenderManage mode.' }
        if ($RestoreAll -and [string]::IsNullOrWhiteSpace($ThreatName)) { throw '-RestoreAll requires -ThreatName.' }
    }

    if ($Apply -and $Mode -notin @('ApplyMigration', 'Clean', 'DefenderManage', 'DataMigration', 'ApplyWin11UpgradeCompatibility', 'RevertWin11UpgradeCompatibility')) {
        throw '-Apply is only valid for ApplyMigration, Clean, DefenderManage, DataMigration, ApplyWin11UpgradeCompatibility, and RevertWin11UpgradeCompatibility modes.'
    }
    if ($EmptyRecycleBin -and $Mode -ne 'Clean') {
        throw '-EmptyRecycleBin is only valid for Clean mode.'
    }
    if ($EmptyRecycleBin -and -not $Apply) {
        throw '-EmptyRecycleBin requires -Apply.'
    }
    if ($WaitTimeoutSeconds -ne 0 -and $Mode -ne 'ApplyWin11UpgradeCompatibility') {
        throw '-WaitTimeoutSeconds is only valid for ApplyWin11UpgradeCompatibility mode.'
    }
    if (-not [string]::IsNullOrWhiteSpace($Win11UpgradeRunId) -and $Mode -ne 'RevertWin11UpgradeCompatibility') {
        throw '-Win11UpgradeRunId is only valid for RevertWin11UpgradeCompatibility mode.'
    }
}

function Assert-DefenderApplyAuthorization {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ExpectedPhrase)

    if (-not $Apply) {
        throw 'This mode is preview-only unless -Apply is provided.'
    }
    if ($ConfirmationPhrase -cne $ExpectedPhrase) {
        throw "Confirmation phrase must be exactly: $ExpectedPhrase"
    }
}

function Get-DefenderAggregateStatus {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][object[]]$Results)

    if (@($Results | Where-Object { $_.Status -eq 'Failure' }).Count -gt 0) {
        return 'Failure'
    }
    if (@($Results | Where-Object { $_.Status -eq 'Partial' }).Count -gt 0) {
        return 'Partial'
    }
    return 'Success'
}

function Invoke-DefenderCombinedScanUpdateStep {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$Component,
        [Parameter(Mandatory = $true)][scriptblock]$Operation
    )

    try {
        $result = @(& $Operation | Select-Object -Last 1)
        if ($result.Count -eq 0 -or $null -eq $result[0]) {
            return New-DefenderResult -Component $Component -Status 'Failure' -Message '更新步骤未返回结果。' -Data $null
        }
        return $result[0]
    }
    catch {
        return New-DefenderResult -Component $Component -Status 'Failure' -Message $_.Exception.Message -Data $null
    }
}

function Register-DefenderAutoUpdateTask {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ToolRoot)

    $taskName = 'AntiDefenderAutoUpdate'
    $oldTaskName = 'DefenderMaintenanceAutoUpdate'
    $processPath = [Diagnostics.Process]::GetCurrentProcess().MainModule.FileName
    $isCompiled = [bool]($processPath -and $processPath -notmatch '(?i)(^|\\)(powershell|pwsh)\.exe$')

    if ($isCompiled) {
        $execute = $processPath
        $argument = '-Mode UpdateDefinitions'
    }
    else {
        $powerShellPath = Get-AntiDefenderPowerShellPath -ToolRoot $ToolRoot
        if (-not $powerShellPath) { throw 'Cannot register daily update: no supported PowerShell host or bundled runtime is available.' }
        $execute = $powerShellPath
        $entryScript = Join-Path $ToolRoot 'scripts\InvokeDefenderMaintenance.ps1'
        $argument = '-NoLogo -NoProfile -ExecutionPolicy Bypass -File "{0}" -Mode UpdateDefinitions' -f $entryScript
    }

    $trigger = New-ScheduledTaskTrigger -Daily -At '03:00'
    $action = New-ScheduledTaskAction -Execute $execute -Argument $argument
    $principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
    $settings = New-ScheduledTaskSettingsSet -StartWhenAvailable -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
    Write-DefenderLog -Component 'AutoUpdate' -Message ('注册每日计划任务：name={0} execute={1} schedule=daily 03:00 principal=SYSTEM' -f $taskName, $execute)
    Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger -Principal $principal -Settings $settings -Force | Out-Null
    $oldTask = Get-ScheduledTask -TaskName $oldTaskName -ErrorAction SilentlyContinue
    if ($null -ne $oldTask) {
        Write-DefenderLog -Component 'AutoUpdate' -Message ('移除旧计划任务：{0}' -f $oldTaskName)
        Unregister-ScheduledTask -TaskName $oldTaskName -Confirm:$false -ErrorAction Stop
    }
    Write-DefenderLog -Component 'AutoUpdate' -Message ('每日计划任务注册完成：{0}' -f $taskName)

    return New-DefenderResult -Component 'AutoUpdate' -Status 'Success' -Message 'Daily auto-update task registered (runs every day at 03:00).' -Data ([pscustomobject][ordered]@{
        TaskName = $taskName
        Command  = "$execute $argument"
    })
}

function Unregister-DefenderAutoUpdateTask {
    [CmdletBinding()]
    param()

    $taskNames = @('AntiDefenderAutoUpdate', 'DefenderMaintenanceAutoUpdate')
    $removed = @()
    foreach ($taskName in $taskNames) {
        $existing = Get-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue
        if ($null -eq $existing) { continue }
        Write-DefenderLog -Component 'AutoUpdate' -Message ('开始移除计划任务：{0}' -f $taskName)
        Unregister-ScheduledTask -TaskName $taskName -Confirm:$false -ErrorAction Stop
        $removed += $taskName
        Write-DefenderLog -Component 'AutoUpdate' -Message ('计划任务已移除：{0}' -f $taskName)
    }
    if ($removed.Count -eq 0) {
        Write-DefenderLog -Component 'AutoUpdate' -Message '新旧每日计划任务均不存在，无需移除。'
    }
    return New-DefenderResult -Component 'AutoUpdate' -Status 'Success' -Message 'Daily auto-update task removed.' -Data ([pscustomobject][ordered]@{ RemovedTaskNames = $removed })
}

$toolRoot = Get-DefenderRuntimeToolRoot

# <BUNDLE:MODULES>
    $moduleOrder = @('RuntimeLayout.psm1', 'PowerShellRuntime.psm1', 'Logging.psm1', 'Common.psm1', 'ReportWriter.psm1', 'DefenderScan.psm1', 'DefenderCommand.psm1', 'ClamAVScan.psm1', 'YaraXScan.psm1', 'CombinedScanFlow.psm1', 'RootkitDetect.psm1', 'MigrationAudit.psm1', 'MigrationApply.psm1', 'SafeCleanup.psm1', 'Win11UpgradeCompatibility.psm1', 'HighResourceProcessCheckUi.psm1', 'HighResourceProcessCheck.psm1')
foreach ($moduleName in $moduleOrder) {
    Import-Module -Name (Join-Path $toolRoot (Join-Path 'scripts\modules' $moduleName)) -Force -DisableNameChecking -ErrorAction Stop
}
# </BUNDLE:MODULES>
Set-DefenderClamAVToolRoot -ToolRoot $toolRoot
Set-DefenderYaraXToolRoot -ToolRoot $toolRoot

$runId = New-DefenderRunId
$startedAt = Get-Date
$results = @()
$exitCode = 0

Initialize-DefenderLogger -ToolRoot $toolRoot -RunId $runId -Mode $Mode
Write-DefenderLog -Component 'Main' -Message '任务开始。'

try {
    Write-DefenderLog -Component 'Environment' -Message '开始检查操作系统版本。'
    $windowsVersion = Get-DefenderWindowsVersion
    if (-not $windowsVersion.IsWindows10OrLater) {
        throw "This tool requires Windows 10 or later. Detected operating system: $($windowsVersion.VersionLabel) (build $($windowsVersion.BuildNumber))."
    }
    Write-DefenderLog -Component 'Environment' -Message ('操作系统检查通过：{0} build={1}' -f $windowsVersion.VersionLabel, $windowsVersion.BuildNumber)
    Write-DefenderLog -Component 'Main' -Message '开始参数校验。'
    Assert-DefenderModeArguments
    Write-DefenderLog -Component 'Main' -Message '参数校验完成。'
    Write-DefenderLog -Component $Mode -Message ('开始执行模式；Apply={0} ScanLevel={1}' -f [bool]$Apply, $ScanLevel)
    switch ($Mode) {
        'Audit' {
            $defenderState = Get-DefenderAntivirusState
            $migrationAudit = Get-DefenderMigrationAudit -ToolRoot $toolRoot -ConfigDirectory $ConfigDirectory
            $applicationCsv = Write-DefenderApplicationsCsv -ToolRoot $toolRoot -RunId $runId -Applications $migrationAudit.Applications
            $cleanupCandidates = @(Get-DefenderCleanupCandidates -ToolRoot $toolRoot -ConfigDirectory $ConfigDirectory)
            $cleanupSummary = @(Get-DefenderCleanupSummary -Candidates $cleanupCandidates)
            $cleanupReadiness = Test-DefenderCleanupReadiness -ToolRoot $toolRoot -ConfigDirectory $ConfigDirectory
            $results += New-DefenderResult -Component 'Audit' -Status 'Success' -Message 'Audit completed without moving or deleting files.' -Data ([pscustomobject][ordered]@{
                SystemDrive       = Get-DefenderDriveSummary -Root ($env:SystemDrive + '\')
                DestinationDrive  = Get-DefenderDriveSummary -Root 'D:\'
                DefenderState     = $defenderState
                MigrationAudit    = $migrationAudit
                CleanupReadiness  = $cleanupReadiness
                CleanupPreview    = $cleanupSummary
                ApplicationsCsv   = $applicationCsv
                OperatingSystem   = $windowsVersion
            })
        }
        'Scan' {
            if (-not (Test-DefenderAdministrator)) {
                throw 'Defender scan requires an elevated PowerShell or EXE session. Start it as Administrator and retry.'
            }
            if ($CancelScan) {
                $results += Stop-DefenderAntivirusScan
            }
            else {
                $results += Invoke-DefenderAntivirusScan -ScanLevel $ScanLevel -CustomPath $CustomPath -BootSectorScan:$BootSectorScan -CpuThrottling $CpuThrottling -DisableRemediation:$DisableRemediation -ReturnHR:$ReturnHR -TimeoutDays $TimeoutDays -SignatureUpdateSource $SignatureUpdateSource -UncPath $UncPath
            }
        }
        'ClamScan' {
            $results += Invoke-DefenderClamAVScan -CustomPath $CustomPath
        }
        'CombinedScan' {
            if (-not (Test-DefenderAdministrator)) {
                throw 'Combined scan requires an elevated PowerShell or EXE session. Start it as Administrator and retry.'
            }
            $updateResults = [System.Collections.Generic.List[object]]::new()
            if ($CombinedScanUpdatePolicy -eq 'UpdateThenScan') {
                $updateSteps = @(
                    [pscustomobject]@{ Component = 'ClamAVRuntimeUpdate'; Message = '开始检查并更新 ClamAV 官方运行包。'; Operation = { Invoke-DefenderClamAVRuntimeUpdate } },
                    [pscustomobject]@{ Component = 'YaraXRuntimeUpdate'; Message = '开始检查并更新 YARA-X 官方运行时。'; Operation = { Invoke-DefenderYaraXRuntimeUpdate } },
                    [pscustomobject]@{ Component = 'YaraXRulesUpdate'; Message = '开始更新 ReversingLabs YARA 恶意软件规则。'; Operation = { Invoke-DefenderYaraXRulesUpdate } },
                    [pscustomobject]@{ Component = 'ClamAVUpdate'; Message = '开始更新 ClamAV 病毒库。'; Operation = { Invoke-DefenderClamAVDatabaseUpdate } },
                    [pscustomobject]@{ Component = 'DefenderSignatureUpdate'; Message = '开始更新 Windows Defender 安全智能。'; Operation = { Invoke-DefenderSignatureUpdate } }
                )
                foreach ($updateStep in $updateSteps) {
                    Write-DefenderLog -Component 'CombinedScan' -Message $updateStep.Message
                    $updateResult = Invoke-DefenderCombinedScanUpdateStep -Component $updateStep.Component -Operation $updateStep.Operation
                    $updateResults.Add($updateResult)
                }
            }
            else {
                Write-DefenderLog -Component 'CombinedScan' -Message '按用户选择跳过在线更新，准备使用本地引擎和病毒库。'
            }

            $localClamStatus = Get-DefenderClamAVLocalScanStatus -ToolRoot $toolRoot
            $scanDecision = Get-DefenderCombinedScanDecision -UpdatePolicy $CombinedScanUpdatePolicy -LocalScanReady ([bool]$localClamStatus.IsReady) -UpdateResults @($updateResults)
            if ($scanDecision.Decision -eq 'Failure') {
                $results += @($updateResults)
                $results += New-DefenderResult -Component 'CombinedScan' -Status 'Failure' -Message $scanDecision.Message -Data $localClamStatus
                break
            }

            foreach ($updateResult in $updateResults) {
                if ($scanDecision.Decision -eq 'FallbackScan' -and $updateResult.Status -eq 'Failure') {
                    $results += New-DefenderResult -Component $updateResult.Component -Status 'Partial' -Message $updateResult.Message -Data $updateResult.Data
                }
                else { $results += $updateResult }
            }
            if ($scanDecision.Status -eq 'Partial') {
                Write-DefenderLog -Level WARN -Component 'CombinedScan' -Message $scanDecision.Message
                $results += New-DefenderResult -Component 'CombinedScan' -Status 'Partial' -Message $scanDecision.Message -Data ([pscustomobject][ordered]@{ FailedUpdateCount = $scanDecision.FailedUpdates.Count; DatabasePath = $localClamStatus.DatabasePath })
            }

            # Windows Defender first when it is usable. Definition updates were
            # already handled above, or skipped by the LocalScan policy.
            $mpCmdRunPath = Get-DefenderMpCmdRunPath
            $defenderService = $null
            $defenderUsable = $false
            if (-not [string]::IsNullOrWhiteSpace($mpCmdRunPath)) {
                $defenderService = Get-Service -Name 'WinDefend' -ErrorAction SilentlyContinue
                $defenderUsable = ($null -ne $defenderService) -and ($defenderService.Status -eq 'Running')
            }
            if (-not $defenderUsable) {
                Write-DefenderLog -Level WARN -Component 'CombinedScan' -Message ('Windows Defender 不可用，跳过 Defender 扫描：path={0} service={1}' -f $mpCmdRunPath, $(if ($null -eq $defenderService) { 'not found' } else { $defenderService.Status }))
                $results += New-DefenderResult -Component 'DefenderScan' -Status 'Skipped' -Message 'Windows Defender (MpCmdRun.exe / WinDefend) is not usable on this system; ClamAV and YARA-X scan stages will continue.' -Data ([pscustomobject][ordered]@{
                    MpCmdRunPath    = Get-DefenderRedactedPath -Path $mpCmdRunPath
                    DefenderService = if ($null -eq $defenderService) { 'WinDefend service not found' } else { [string]$defenderService.Status }
                })
            }
            else {
                Write-DefenderLog -Component 'CombinedScan' -Message '阶段 6/8：开始 Windows Defender 扫描。'
                $results += Invoke-DefenderAntivirusScan -ScanLevel $ScanLevel -CustomPath $CustomPath -SkipSignatureUpdate
            }
            Write-DefenderLog -Component 'CombinedScan' -Message '开始 ClamAV 扫描。'
            $results += Invoke-DefenderClamAVScan -CustomPath $CustomPath -SkipDatabaseUpdate
            $yaraStatus = Get-DefenderYaraXLocalScanStatus -ToolRoot $toolRoot
            if ($yaraStatus.IsReady) {
                Write-DefenderLog -Component 'CombinedScan' -Message '开始 YARA-X 规则扫描（仅报告命中，不自动处置）。'
                $results += Invoke-DefenderYaraXScan -CustomPath $CustomPath
            }
            else {
                $skipMessage = 'YARA-X 本地引擎或规则库不可用，已跳过该可选引擎：' + [string]::Join('、', [string[]]$yaraStatus.MissingRequirements)
                Write-DefenderLog -Level WARN -Component 'CombinedScan' -Message $skipMessage
                $results += New-DefenderResult -Component 'YaraXScan' -Status 'Skipped' -Message $skipMessage -Data $yaraStatus
            }
        }
        'RootkitDetect' {
            $results += Invoke-DefenderRootkitDetection
        }
        'HighResourceProcessCheck' {
            $results += Invoke-DefenderHighResourceProcessCheck -ToolRoot $toolRoot -CancelFile $CancelFile
        }
        'DefenderManage' {
            if (-not (Test-DefenderAdministrator)) {
                throw 'Defender management commands require an elevated PowerShell or EXE session. Start it as Administrator and retry.'
            }
            if (Test-DefenderManagementCommandIsWrite -Command $DefenderCommand) {
                Assert-DefenderApplyAuthorization -ExpectedPhrase 'DEFENDER-MANAGE'
            }
            $results += Invoke-DefenderManagementCommand -Command $DefenderCommand -TargetPath $TargetPath -ThreatName $ThreatName -RestoreAll:$RestoreAll -RestoreLocation $RestoreLocation -DefinitionAction $DefinitionAction -DlpTrace:$DlpTrace -SupportLogLocation $SupportLogLocation -Apply:$Apply
        }
        'PrepareMigration' {
            $preflight = Get-DefenderMigrationPreflight -ToolRoot $toolRoot -ConfigDirectory $ConfigDirectory
            $results += New-DefenderResult -Component 'MigrationPreflight' -Status 'Preview' -Message 'Migration preflight completed without copying or moving files.' -Data $preflight
        }
        'ApplyMigration' {
            Assert-DefenderApplyAuthorization -ExpectedPhrase 'MIGRATE-TO-D'
            $results += @(Invoke-DefenderApprovedMigrations -ToolRoot $toolRoot -RunId $runId -ConfigDirectory $ConfigDirectory)
        }
        'SoftwareMove' {
            # Scan only: list the non-system software directories that live on C:.
            if ([string]::IsNullOrWhiteSpace($TargetDrive)) {
                throw '-TargetDrive is required for SoftwareMove mode so a recommendation can be generated.'
            }
            $scanEntries = @(Get-DefenderSoftwareDirectoryScan -TargetDrive $TargetDrive -ToolRoot $toolRoot -ConfigDirectory $ConfigDirectory)
            [Int64]$scanTotalBytes = 0
            if ($scanEntries.Count -gt 0) {
                $scanTotalBytes = [Int64](($scanEntries | Measure-Object -Property ByteCount -Sum).Sum)
            }
            $results += New-DefenderResult -Component 'SoftwareMove' -Status 'Success' -Message 'Scan only: no software directory was moved.' -Data ([pscustomobject][ordered]@{
                ScannedRoots   = @(
                    (Join-Path $env:SystemDrive 'Program Files'),
                    (Join-Path $env:SystemDrive 'Program Files (x86)'),
                    (Join-Path $env:LOCALAPPDATA 'Programs')
                )
                DirectoryCount = $scanEntries.Count
                TotalMegabytes = [math]::Round($scanTotalBytes / 1MB, 1)
                Directories    = @($scanEntries | Select-Object -First 200)
            })
        }
        'DataMigration' {
            if ([string]::IsNullOrWhiteSpace($TargetDrive)) {
                throw '-TargetDrive is required for DataMigration mode (for example -TargetDrive D:\).'
            }
            if ($Apply) {
                Assert-DefenderApplyAuthorization -ExpectedPhrase 'MOVE-USER-DATA'
                if (-not (Test-DefenderAdministrator)) {
                    throw 'Applying the user data migration requires an elevated PowerShell or EXE session. Start it as Administrator and retry.'
                }
            }
            $results += @(Invoke-DefenderUserDataMigration -TargetDriveRoot $TargetDrive -ToolRoot $toolRoot -RunId $runId -Apply:$Apply)
        }
        'Clean' {
            $cleanupCandidates = @(Get-DefenderCleanupCandidates -ToolRoot $toolRoot -ConfigDirectory $ConfigDirectory)
            $cleanupSummary = @(Get-DefenderCleanupSummary -Candidates $cleanupCandidates)
            $cleanupReadiness = Test-DefenderCleanupReadiness -ToolRoot $toolRoot -ConfigDirectory $ConfigDirectory
            if (-not $Apply) {
                $results += New-DefenderResult -Component 'CleanupPreview' -Status 'Preview' -Message 'Cleanup is a preview. Re-run with -Apply and the confirmation phrase only after reviewing this report.' -Data ([pscustomobject][ordered]@{
                    Readiness = $cleanupReadiness
                    Summary   = $cleanupSummary
                    Candidates = $cleanupCandidates
                })
                break
            }

            Assert-DefenderApplyAuthorization -ExpectedPhrase 'CLEAN-C-DRIVE'
            if (-not (Test-DefenderAdministrator)) {
                throw 'Cleanup apply mode requires an elevated PowerShell or EXE session. Start it as Administrator and retry.'
            }
            if (-not $cleanupReadiness.Ready) {
                throw "Cleanup is blocked: pending portable candidates=$($cleanupReadiness.PendingPortableCandidates); unacknowledged installed apps=$($cleanupReadiness.UnacknowledgedInstalledApps)."
            }
        $results += Invoke-DefenderSafeCleanup -ToolRoot $toolRoot -RunId $runId -Candidates $cleanupCandidates -EmptyRecycleBin:$EmptyRecycleBin
        }
        'PrepareWin11Upgrade' {
            $results += Get-DefenderWin11UpgradePreflight -ToolRoot $toolRoot -ConfigDirectory $ConfigDirectory
        }
        'ApplyWin11UpgradeCompatibility' {
            Assert-DefenderApplyAuthorization -ExpectedPhrase 'ALLOW-WIN11-COMPAT-BYPASS'
            if (-not (Test-DefenderAdministrator)) {
                throw 'Windows 11 compatibility application requires an elevated PowerShell or EXE session. Start it as Administrator and retry.'
            }
            $results += Invoke-DefenderWin11UpgradeCompatibility -ToolRoot $toolRoot -RunId $runId
        }
        'RevertWin11UpgradeCompatibility' {
            Assert-DefenderApplyAuthorization -ExpectedPhrase 'RESTORE-WIN11-COMPATIBILITY'
            if ([string]::IsNullOrWhiteSpace($Win11UpgradeRunId)) {
                throw '-Win11UpgradeRunId is required for RevertWin11UpgradeCompatibility mode.'
            }
            if (-not (Test-DefenderAdministrator)) {
                throw 'Windows 11 compatibility revert requires an elevated PowerShell or EXE session. Start it as Administrator and retry.'
            }
            $results += Invoke-DefenderWin11UpgradeRevert -ToolRoot $toolRoot -RunId $Win11UpgradeRunId
        }
        'UpdateDefinitions' {
            if (-not (Test-DefenderAdministrator)) {
                throw 'Virus definition update requires an elevated PowerShell or EXE session. Start it as Administrator and retry.'
            }
            Write-DefenderLog -Component 'UpdateDefinitions' -Message '开始检查并更新 ClamAV 官方运行包。'
            $clamRuntimeUpdate = Invoke-DefenderClamAVRuntimeUpdate
            $results += $clamRuntimeUpdate
            if ($clamRuntimeUpdate.Status -ne 'Success') { throw 'ClamAV official runtime update failed; definition update stopped.' }
            Set-DefenderClamAVToolRoot -ToolRoot $toolRoot
            Write-DefenderLog -Component 'UpdateDefinitions' -Message '开始检查并更新 YARA-X 官方运行时。'
            $results += Invoke-DefenderYaraXRuntimeUpdate
            Write-DefenderLog -Component 'UpdateDefinitions' -Message '开始更新 ReversingLabs YARA 恶意软件规则。'
            $results += Invoke-DefenderYaraXRulesUpdate
            Write-DefenderLog -Component 'UpdateDefinitions' -Message '开始更新 ClamAV 病毒库。'
            $results += @(Invoke-DefenderClamAVDatabaseUpdate)
            Write-DefenderLog -Component 'UpdateDefinitions' -Message '开始更新 Windows Defender 安全智能。'
            $results += @(Invoke-DefenderSignatureUpdate)
        }
        'PrepareReleaseAssets' {
            Write-DefenderLog -Component 'PrepareReleaseAssets' -Message '开始检查并更新 ClamAV 官方运行包。'
            $clamRuntimeResult = Invoke-DefenderClamAVRuntimeUpdate
            $results += $clamRuntimeResult
            if ($clamRuntimeResult.Status -ne 'Success') { throw 'ClamAV runtime could not be verified for the release package.' }

            Write-DefenderLog -Component 'PrepareReleaseAssets' -Message '开始检查并更新 YARA-X 官方运行时。'
            $yaraRuntimeResult = Invoke-DefenderYaraXRuntimeUpdate
            $results += $yaraRuntimeResult
            if ($yaraRuntimeResult.Status -ne 'Success') { throw 'YARA-X runtime could not be verified for the release package.' }

            Write-DefenderLog -Component 'PrepareReleaseAssets' -Message '开始更新并验证 ReversingLabs YARA 规则。'
            $yaraRulesResult = Invoke-DefenderYaraXRulesUpdate -BundledOnly
            $results += $yaraRulesResult
            if ($yaraRulesResult.Status -ne 'Success') { throw 'YARA-X rules could not be refreshed for the release package.' }

            Write-DefenderLog -Component 'PrepareReleaseAssets' -Message '开始更新 ClamAV 病毒库。'
            $clamDatabaseResults = @(Invoke-DefenderClamAVDatabaseUpdate)
            $results += $clamDatabaseResults
            if (@($clamDatabaseResults | Where-Object Status -ne 'Success').Count -gt 0) {
                throw 'ClamAV signatures could not be refreshed for the release package.'
            }

            $clamStatus = Get-DefenderClamAVLocalScanStatus -ToolRoot $toolRoot
            $yaraStatus = Get-DefenderYaraXLocalScanStatus -ToolRoot $toolRoot -BundledOnly
            if (-not $clamStatus.IsReady) { throw 'ClamAV runtime or signature database is incomplete after release preparation.' }
            if (-not $yaraStatus.IsReady) { throw 'YARA-X runtime or active rule database is incomplete after release preparation.' }
        }
        'RegisterAutoUpdate' {
            if (-not (Test-DefenderAdministrator)) {
                throw 'Registering the auto-update task requires an elevated PowerShell or EXE session. Start it as Administrator and retry.'
            }
            $results += Register-DefenderAutoUpdateTask -ToolRoot $toolRoot
        }
        'UnregisterAutoUpdate' {
            if (-not (Test-DefenderAdministrator)) {
                throw 'Removing the auto-update task requires an elevated PowerShell or EXE session. Start it as Administrator and retry.'
            }
            $results += Unregister-DefenderAutoUpdateTask
        }
    }
}
catch {
    $exitCode = 2
    Write-DefenderLog -Level ERROR -Component $Mode -Message ('任务步骤失败：{0}' -f $_.Exception.Message)
    $results += New-DefenderResult -Component $Mode -Status 'Failure' -Message $_.Exception.Message -Data $null
}

if (Get-DefenderLoggerIncomplete) {
    $results += New-DefenderResult -Component 'Logging' -Status 'Partial' -Message '部分运行日志写入失败；请检查控制台/启动器输出。' -Data $null
}

foreach ($result in $results) {
    Write-DefenderLog -Level $(if ($result.Status -eq 'Failure') { 'ERROR' } elseif ($result.Status -eq 'Partial') { 'WARN' } else { 'INFO' }) -Component $result.Component -Message ('步骤结果：status={0} message={1}' -f $result.Status, $result.Message)
}

$finishedAt = Get-Date
$runStatus = Get-DefenderAggregateStatus -Results $results
if ($runStatus -eq 'Partial' -and $exitCode -eq 0) {
    $exitCode = 1
}
if ($runStatus -eq 'Failure' -and $exitCode -eq 0) {
    $exitCode = 2
}

$runData = [pscustomobject][ordered]@{
    RunId       = $runId
    Mode        = $Mode
    Status      = $runStatus
    StartedAt   = $startedAt.ToString('o')
    FinishedAt  = $finishedAt.ToString('o')
    Results     = $results
}

Write-DefenderLog -Component $Mode -Message ('模式执行完成；Status={0} ExitCode={1} Duration={2}s' -f $runStatus, $exitCode, [math]::Round(($finishedAt - $startedAt).TotalSeconds, 2))

try {
    $reportPaths = $null
    Write-DefenderLog -Component 'Report' -Message '开始生成运行报告。'
    $reportPaths = Write-DefenderRunReport -ToolRoot $toolRoot -RunData $runData
    Write-DefenderLog -Component 'Report' -Message ('报告生成完成：{0}' -f $reportPaths.MarkdownPath)
}
catch {
    Write-Error "Run completed but the report could not be written: $($_.Exception.Message)"
    Write-DefenderLog -Level ERROR -Component 'Report' -Message ('报告生成失败：{0}' -f $_.Exception.Message)
    if ($exitCode -eq 0) {
        $exitCode = 2
    }
}

Write-DefenderLog -Component 'Main' -Message ('任务结束；日志文件：{0}' -f (Join-Path (Join-Path $toolRoot 'reports') (Join-Path $startedAt.ToString('yyyyMMdd') ('Run{0}Log.log' -f $runId))))
if (Get-DefenderLoggerIncomplete) {
    Write-Error '本次日志不完整；详细日志写入失败，业务结果请结合本次输出和报告检查。'
    $runStatus = 'Partial'
    $runData.Status = $runStatus
    if (@($runData.Results | Where-Object { $_.Component -eq 'Logging' }).Count -eq 0) {
        $runData.Results += New-DefenderResult -Component 'Logging' -Status 'Partial' -Message '部分运行日志写入失败。' -Data $null
    }
    if ($exitCode -eq 0) { $exitCode = 1 }
    if ($null -ne $reportPaths) {
        try { $reportPaths = Write-DefenderRunReport -ToolRoot $toolRoot -RunData $runData } catch { }
    }
}
Write-Host "Status: $runStatus"
if ($null -ne $reportPaths) { Write-Host "Report: $($reportPaths.MarkdownPath)" }

exit $exitCode
