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

$script:EmbeddedDefenderConfigurations = @{
    'MigrationAllowlist.json' = 'ewogICJzY2hlbWFWZXJzaW9uIjogMSwKICAiY2FuZGlkYXRlcyI6IFtdLAogICJtYW51YWxSZWluc3RhbGxBY2tub3dsZWRnZW1lbnRzIjogW10KfQo='
    'CleanupPolicy.json' = 'ewogICJzY2hlbWFWZXJzaW9uIjogMSwKICAibWluaW11bUFnZURheXMiOiA3LAogICJlbmFibGVkQ2F0ZWdvcmllcyI6IFsKICAgICJVc2VyVGVtcCIsCiAgICAiV2luZG93c1RlbXAiLAogICAgIldpbmRvd3NFcnJvclJlcG9ydGluZyIKICBdLAogICJleGNsdWRlZENhdGVnb3JpZXMiOiBbCiAgICAiRG93bmxvYWRzIiwKICAgICJQcmVmZXRjaCIsCiAgICAiV2luZG93c1VwZGF0ZURhdGFTdG9yZSIsCiAgICAiRHJpdmVyQmFja3VwcyIsCiAgICAiRGVmZW5kZXJDYWNoZSIsCiAgICAiVXNlckRvY3VtZW50cyIsCiAgICAiQnJvd3NlckNhY2hlIgogIF0KfQo='
    'Win11UpgradeCompatibility.json' = 'ewogICJzY2hlbWFWZXJzaW9uIjogMSwKICAiZW5hYmxlZCI6IGZhbHNlLAogICJkZWZhdWx0V2FpdFRpbWVvdXRTZWNvbmRzIjogMTgwMCwKICAibWluaW11bVdhaXRUaW1lb3V0U2Vjb25kcyI6IDYwLAogICJtYXhpbXVtV2FpdFRpbWVvdXRTZWNvbmRzIjogNzIwMCwKICAicG9sbEludGVydmFsU2Vjb25kcyI6IDIKfQo='
}

Set-StrictMode -Version Latest

function Publish-AntiDefenderVerifiedRuntime {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][ValidatePattern('^[A-Za-z][A-Za-z0-9]*$')][string]$Module,
        [Parameter(Mandatory = $true)][string]$StagePath
    )

    $root = [IO.Path]::GetFullPath($ToolRoot).TrimEnd('\')
    $downloadsRoot = [IO.Path]::GetFullPath((Join-Path $root 'downloads')).TrimEnd('\')
    $runtimePath = [IO.Path]::GetFullPath((Join-Path $root ('runtimes\' + $Module))).TrimEnd('\')
    $stage = [IO.Path]::GetFullPath($StagePath).TrimEnd('\')
    if (-not $downloadsRoot.StartsWith($root + '\', [StringComparison]::OrdinalIgnoreCase) -or
        -not $runtimePath.StartsWith($root + '\', [StringComparison]::OrdinalIgnoreCase) -or
        -not $stage.StartsWith($downloadsRoot + '\', [StringComparison]::OrdinalIgnoreCase)) {
        throw 'Runtime publication paths must stay under the project runtimes and downloads directories.'
    }
    if (-not (Test-Path -LiteralPath $stage -PathType Container)) { throw "Verified staging directory is missing: $stage" }
    foreach ($path in @($root, $downloadsRoot, $stage, (Split-Path -Parent $runtimePath))) {
        if ((Get-Item -LiteralPath $path -Force -ErrorAction Stop).Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "Runtime publication cannot traverse a reparse point: $path"
        }
    }
    $stagePrefix = $stage + '\'
    $fileHashes = @{}
    foreach ($file in @(Get-ChildItem -LiteralPath $stage -File -Recurse -ErrorAction Stop)) {
        if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Staged runtime contains a reparse point: $($file.FullName)" }
        $fileHashes[$file.FullName.Substring($stagePrefix.Length)] = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash
    }
    if ($fileHashes.Count -eq 0) { throw "Verified staging directory contains no files: $stage" }
    $backup = Join-Path $downloadsRoot ('{0}Previous-{1}' -f $Module, [guid]::NewGuid().ToString('N'))
    $hadRuntime = Test-Path -LiteralPath $runtimePath -PathType Container
    if ($hadRuntime) {
        if ((Get-Item -LiteralPath $runtimePath -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "Runtime directory is a reparse point: $runtimePath"
        }
        [IO.Directory]::Move($runtimePath, $backup)
    }
    try {
        [IO.Directory]::Move($stage, $runtimePath)
        foreach ($relative in $fileHashes.Keys) {
            $published = Join-Path $runtimePath $relative
            if (-not (Test-Path -LiteralPath $published -PathType Leaf) -or
                (Get-FileHash -LiteralPath $published -Algorithm SHA256).Hash -ne $fileHashes[$relative]) {
                throw "Published runtime file differs from verified staging: $relative"
            }
        }
    }
    catch {
        if (Test-Path -LiteralPath $runtimePath -PathType Container) {
            [IO.Directory]::Move($runtimePath, $stage)
        }
        if ($hadRuntime -and (Test-Path -LiteralPath $backup -PathType Container)) {
            [IO.Directory]::Move($backup, $runtimePath)
        }
        throw
    }
    if ($hadRuntime -and (Test-Path -LiteralPath $backup -PathType Container)) {
        Remove-Item -LiteralPath $backup -Recurse -Force -ErrorAction Stop
    }
    return $runtimePath
}

Set-StrictMode -Version Latest

function Get-AntiDefenderPowerShellArchitecture {
    $architecture = [string]$env:PROCESSOR_ARCHITECTURE
    if (-not [string]::IsNullOrWhiteSpace($env:PROCESSOR_ARCHITEW6432)) {
        $architecture = [string]$env:PROCESSOR_ARCHITEW6432
    }

    switch -Regex ($architecture) {
        '(?i)^AMD64$' { return 'x64' }
        '(?i)^ARM64$' { return 'arm64' }
        default { throw "当前设备架构不受随包 PowerShell 运行时支持：$architecture" }
    }
}

function Test-AntiDefenderPowerShellHost {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [version]$MinimumVersion = [version]'7.0',
        [version]$ExactVersion
    )

    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return $false }
    $probePath = Join-Path ([IO.Path]::GetTempPath()) ('AntiDefenderPowerShell{0}.txt' -f [guid]::NewGuid().ToString('N'))
    try {
        $process = Start-Process -FilePath $Path -ArgumentList @('-NoLogo', '-NoProfile', '-NonInteractive', '-Command', '[Console]::Write(($PSVersionTable.PSEdition + ''|'' + $PSVersionTable.PSVersion.ToString()))') -WindowStyle Hidden -Wait -PassThru -RedirectStandardOutput $probePath -ErrorAction Stop
        if ($process.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $probePath -PathType Leaf)) { return $false }
        $parts = (Get-Content -LiteralPath $probePath -Raw).Trim() -split '\|', 2
        if ($parts.Count -ne 2) { return $false }
        if ($parts[0] -ne 'Core') { return $false }
        if ($PSBoundParameters.ContainsKey('ExactVersion')) { return ([version]$parts[1] -eq $ExactVersion) }
        return ([version]$parts[1] -ge $MinimumVersion)
    }
    catch { return $false }
    finally { Remove-Item -LiteralPath $probePath -Force -ErrorAction SilentlyContinue }
}

function Get-AntiDefenderPowerShellPath {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [version]$MinimumVersion = [version]'7.0',
        [switch]$InstalledOnly
    )

    $runtimeRoot = Join-Path $ToolRoot 'runtimes\powershell'
    $installedPowerShell7Candidates = @()
    foreach ($programFilesRoot in @($env:ProgramW6432, $env:ProgramFiles, ${env:ProgramFiles(x86)})) {
        if ([string]::IsNullOrWhiteSpace($programFilesRoot)) { continue }
        $installedPowerShell7Candidates += Join-Path $programFilesRoot 'PowerShell\7\pwsh.exe'
    }
    $installedPwshCommands = @(Get-Command -Name 'pwsh.exe' -All -ErrorAction SilentlyContinue)
    foreach ($installedPwsh in $installedPwshCommands) {
        if (-not [string]::IsNullOrWhiteSpace($installedPwsh.Source)) { $installedPowerShell7Candidates += $installedPwsh.Source }
    }
    $runtimePathPrefix = [IO.Path]::GetFullPath($runtimeRoot).TrimEnd('\') + '\'
    $minimumPowerShell7Version = if ($MinimumVersion -gt [version]'7.0') { $MinimumVersion } else { [version]'7.0' }
    foreach ($installedCandidate in @($installedPowerShell7Candidates | Select-Object -Unique)) {
        if (-not (Test-Path -LiteralPath $installedCandidate -PathType Leaf)) { continue }
        $installedPath = [IO.Path]::GetFullPath($installedCandidate)
        if ($installedPath.StartsWith($runtimePathPrefix, [StringComparison]::OrdinalIgnoreCase)) { continue }
        if (Test-AntiDefenderPowerShellHost -Path $installedPath -MinimumVersion $minimumPowerShell7Version) { return $installedPath }
    }
    if ($InstalledOnly) { return $null }

    if (Test-Path -LiteralPath $runtimeRoot -PathType Container) {
        $directCandidate = Join-Path $runtimeRoot 'pwsh.exe'
        if (Test-AntiDefenderPowerShellHost -Path $directCandidate -MinimumVersion $minimumPowerShell7Version) { return $directCandidate }
        $runtimeDirectories = @(Get-ChildItem -LiteralPath $runtimeRoot -Directory -ErrorAction SilentlyContinue | Where-Object { $_.Name -match '^\d+\.\d+' } | Sort-Object { [version]$_.Name } -Descending)
        foreach ($runtimeDirectory in $runtimeDirectories) {
            $candidate = Join-Path $runtimeDirectory.FullName 'pwsh.exe'
            if (Test-AntiDefenderPowerShellHost -Path $candidate -MinimumVersion $minimumPowerShell7Version) { return $candidate }
        }
    }

    return $null
}

function Get-AntiDefenderPowerShellRuntime {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ToolRoot)

    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $architecture = Get-AntiDefenderPowerShellArchitecture
    $releaseUri = 'https://api.github.com/repos/PowerShell/PowerShell/releases/latest'
    $headers = @{ 'User-Agent' = 'AntiDefender'; 'Accept' = 'application/vnd.github+json' }
    $release = Invoke-RestMethod -Uri $releaseUri -Headers $headers -UseBasicParsing -ErrorAction Stop
    if ($release.prerelease -or $release.tag_name -notmatch '^v(?<version>\d+\.\d+\.\d+)$') {
        throw "GitHub 返回的 PowerShell 最新版本不是正式稳定版本：$($release.tag_name)"
    }
    $version = $Matches.version
    $assetName = 'PowerShell-{0}-win-{1}.zip' -f $version, $architecture
    $zipAsset = @($release.assets | Where-Object { $_.name -ceq $assetName } | Select-Object -First 1)
    $hashAsset = @($release.assets | Where-Object { $_.name -ceq 'hashes.sha256' } | Select-Object -First 1)
    if ($zipAsset.Count -ne 1 -or $hashAsset.Count -ne 1) { throw "PowerShell $version 正式发布缺少运行包或官方 SHA-256 清单：$assetName" }

    $runtimeRoot = Join-Path $ToolRoot 'runtimes\powershell'
    $downloadRoot = Join-Path $ToolRoot 'downloads'
    $stageRoot = Join-Path $downloadRoot ('PowerShellStaging-{0}-{1}' -f $version, [guid]::NewGuid().ToString('N'))
    $destination = $runtimeRoot
    New-Item -ItemType Directory -Path $downloadRoot -Force | Out-Null
    $zipPath = Join-Path $downloadRoot $assetName
    $hashPath = Join-Path $downloadRoot 'hashes.sha256'
    Invoke-WebRequest -Uri $hashAsset.browser_download_url -OutFile $hashPath -UseBasicParsing -Headers @{ 'User-Agent' = 'AntiDefender' } -ErrorAction Stop

    $hashText = [IO.File]::ReadAllText($hashPath)
    $escapedName = [regex]::Escape($assetName)
    $match = [regex]::Match($hashText, '(?im)^\s*(?<hash>[0-9a-f]{64})\s+\*?' + $escapedName + '\s*$')
    if (-not $match.Success) { throw "官方 SHA-256 清单中没有 $assetName。" }
    $expectedHash = $match.Groups['hash'].Value.ToUpperInvariant()
    $archiveIsCurrent = $false
    if (Test-Path -LiteralPath $zipPath -PathType Leaf) {
        $cachedHash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToUpperInvariant()
        $archiveIsCurrent = ($cachedHash -eq $expectedHash)
    }
    if (-not $archiveIsCurrent) {
        Invoke-WebRequest -Uri $zipAsset.browser_download_url -OutFile $zipPath -UseBasicParsing -Headers @{ 'User-Agent' = 'AntiDefender' } -ErrorAction Stop
    }
    $actualHash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToUpperInvariant()
    if ($actualHash -ne $expectedHash) { throw "PowerShell ZIP SHA-256 校验失败：expected=$expectedHash actual=$actualHash" }

    $pwshPath = Join-Path $destination 'pwsh.exe'
    $installedRuntimeIsCurrent = Test-AntiDefenderPowerShellHost -Path $pwshPath -ExactVersion ([version]$version)
    if ($installedRuntimeIsCurrent) {
        $installedSignature = Get-AuthenticodeSignature -LiteralPath $pwshPath
        $installedRuntimeIsCurrent = $installedSignature.Status -eq 'Valid' -and $installedSignature.SignerCertificate.Subject -match '(?i)Microsoft Corporation'
    }
    if (-not $installedRuntimeIsCurrent) {
        New-Item -ItemType Directory -Path $stageRoot -Force | Out-Null
        Expand-Archive -LiteralPath $zipPath -DestinationPath $stageRoot -Force
        $stagedPwsh = Join-Path $stageRoot 'pwsh.exe'
        if (-not (Test-Path -LiteralPath $stagedPwsh -PathType Leaf)) { throw "PowerShell ZIP 解压后缺少 pwsh.exe：$assetName" }
        $signature = Get-AuthenticodeSignature -LiteralPath $stagedPwsh
        if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(?i)Microsoft Corporation') {
            throw "PowerShell pwsh.exe 的 Microsoft Authenticode 签名验证失败：status=$($signature.Status)"
        }
        if (-not (Test-AntiDefenderPowerShellHost -Path $stagedPwsh -ExactVersion ([version]$version))) {
            throw "下载的 PowerShell 暂存运行时不能以预期版本启动：$version"
        }
        $layoutModule = Join-Path $ToolRoot 'scripts\modules\RuntimeLayout.psm1'
        Import-Module -Name $layoutModule -Force -ErrorAction Stop
        Publish-AntiDefenderVerifiedRuntime -ToolRoot $ToolRoot -Module 'powershell' -StagePath $stageRoot | Out-Null
        if (-not (Test-AntiDefenderPowerShellHost -Path $pwshPath -ExactVersion ([version]$version))) {
            throw "安装后的 PowerShell 运行时启动探测失败：$pwshPath"
        }
    }
    if (-not (Test-AntiDefenderPowerShellHost -Path $pwshPath -ExactVersion ([version]$version))) {
        throw "下载的 PowerShell 运行时验证失败：$pwshPath"
    }

    $integrity = [ordered]@{
        Version = $version
        Architecture = $architecture
        Asset = $assetName
        Sha256 = $expectedHash
        Source = $zipAsset.browser_download_url
        UpdatedUtc = [DateTime]::UtcNow.ToString('o')
    }
    [IO.File]::WriteAllText((Join-Path $destination 'AntiDefenderRuntime.json'), ($integrity | ConvertTo-Json -Depth 4), (New-Object System.Text.UTF8Encoding($false)))
    return [pscustomobject]@{ Version = $version; Path = $pwshPath; ArchivePath = $zipPath; Sha256 = $expectedHash; Architecture = $architecture }
}

function Update-AntiDefenderPowerShellRuntimeManifest {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ToolRoot)

    $manifestPath = Join-Path $ToolRoot 'Sha256Sums.txt'
    $runtimeRoot = Join-Path $ToolRoot 'runtimes\powershell'
    if (-not (Test-Path -LiteralPath $manifestPath -PathType Leaf)) { return }
    $existingLines = @(Get-Content -LiteralPath $manifestPath -ErrorAction Stop | Where-Object { $_ -notmatch '^\s*[0-9A-Fa-f]{64}\s+\*runtimes\\(?:dependencies\\)?powershell\\' })
    $runtimeLines = @()
    foreach ($file in @(Get-ChildItem -LiteralPath $runtimeRoot -File -Recurse | Sort-Object FullName)) {
        $relativePath = $file.FullName.Substring(([IO.Path]::GetFullPath($ToolRoot).TrimEnd('\') + '\').Length).Replace('/', '\')
        $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToUpperInvariant()
        $runtimeLines += ('{0} *{1}' -f $hash, $relativePath)
    }
    $allLines = @($existingLines + $runtimeLines | Sort-Object -Unique)
    $temporaryPath = $manifestPath + '.tmp'
    [IO.File]::WriteAllLines($temporaryPath, [string[]]$allLines, [Text.Encoding]::ASCII)
    Move-Item -LiteralPath $temporaryPath -Destination $manifestPath -Force
}

Set-StrictMode -Version Latest

$script:DefenderLogger = [pscustomobject]@{
    ToolRoot              = ''
    LogDirectory          = ''
    RunId                 = ''
    Mode                  = ''
    CurrentLogPath        = ''
    IsInitialized         = $false
    IsIncomplete          = $false
    WriteErrorReported    = $false
    MaxSegmentBytes       = 10MB
    RetentionDays         = 30
    MaxDirectoryBytes     = 1GB
    TargetDirectoryBytes  = 800MB
}

function Get-DefenderLogSegmentPaths {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$BasePath)

    $paths = @($BasePath)
    $directory = Split-Path -Parent $BasePath
    $baseName = [System.IO.Path]::GetFileNameWithoutExtension($BasePath)
    foreach ($file in @(Get-ChildItem -LiteralPath $directory -Filter ($baseName + '.*.log') -File -ErrorAction SilentlyContinue)) {
        if ($file.Name -match ('^' + [regex]::Escape($baseName) + '\.(\d+)\.log$')) {
            $paths += $file.FullName
        }
    }
    return @($paths | Sort-Object { if ($_ -eq $BasePath) { 0 } else { [int]([regex]::Match($_, '\.(\d+)\.log$').Groups[1].Value) } })
}

function Rotate-DefenderLogSegment {
    [CmdletBinding()]
    param()

    $basePath = $script:DefenderLogger.CurrentLogPath
    $paths = @(Get-DefenderLogSegmentPaths -BasePath $basePath)
    for ($index = $paths.Count - 1; $index -ge 0; $index--) {
        $sourcePath = $paths[$index]
        $segmentNumber = if ($sourcePath -eq $basePath) { 1 } else { [int]([regex]::Match($sourcePath, '\.(\d+)\.log$').Groups[1].Value) + 1 }
        $targetPath = '{0}.{1}.log' -f [System.IO.Path]::Combine((Split-Path -Parent $basePath), [System.IO.Path]::GetFileNameWithoutExtension($basePath)), $segmentNumber
        if (Test-Path -LiteralPath $targetPath) { Remove-Item -LiteralPath $targetPath -Force -ErrorAction Stop }
        Move-Item -LiteralPath $sourcePath -Destination $targetPath -ErrorAction Stop
    }
}

function Test-DefenderLogFileActive {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][System.IO.FileInfo]$File)

    if ($File.Name -match '^Run\d{17}P(\d+)[0-9A-F]{6}Log(?:\.\d+)?\.log$') {
        try {
            Get-Process -Id ([int]$Matches[1]) -ErrorAction Stop | Out-Null
            return $true
        }
        catch { return $false }
    }
    if ($File.Name -match '^Launcher(\d{8})Log\.log$' -and $Matches[1] -eq (Get-Date -Format 'yyyyMMdd')) {
        return $true
    }
    return $false
}

function Invoke-DefenderLogRetention {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$LogDirectory)

    $cutoff = (Get-Date).AddDays(-$script:DefenderLogger.RetentionDays)
    $files = @(Get-ChildItem -LiteralPath $LogDirectory -File -Filter '*.log' -Recurse -ErrorAction SilentlyContinue)
    $removedFiles = @()
    foreach ($file in $files) {
        if ($file.LastWriteTime -lt $cutoff -and $file.FullName -ne $script:DefenderLogger.CurrentLogPath -and -not (Test-DefenderLogFileActive -File $file)) {
            try {
                Remove-Item -LiteralPath $file.FullName -Force -ErrorAction Stop
                $removedFiles += ('超期清理：{0} bytes={1}' -f $file.FullName, $file.Length)
            }
            catch {
                $removedFiles += ('超期清理失败：{0} reason={1}' -f $file.FullName, $_.Exception.Message)
            }
        }
    }

    $files = @(Get-ChildItem -LiteralPath $LogDirectory -File -Filter '*.log' -Recurse -ErrorAction SilentlyContinue | Sort-Object LastWriteTime)
    [Int64]$totalBytes = ($files | Measure-Object -Property Length -Sum).Sum
    if ($totalBytes -le $script:DefenderLogger.MaxDirectoryBytes) { return $removedFiles }

    foreach ($file in $files) {
        if ($totalBytes -le $script:DefenderLogger.TargetDirectoryBytes) { break }
        if ($file.FullName -eq $script:DefenderLogger.CurrentLogPath -or (Test-DefenderLogFileActive -File $file)) { continue }
        try {
            Remove-Item -LiteralPath $file.FullName -Force -ErrorAction Stop
            $totalBytes -= [Int64]$file.Length
            $removedFiles += ('容量清理：{0} bytes={1}' -f $file.FullName, $file.Length)
        }
        catch {
            $removedFiles += ('容量清理失败：{0} reason={1}' -f $file.FullName, $_.Exception.Message)
        }
    }
    return $removedFiles
}

function Move-DefenderLegacyLoggerFiles {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ToolRoot)

    $legacyDirectory = Join-Path $ToolRoot 'loggers'
    if (-not (Test-Path -LiteralPath $legacyDirectory -PathType Container)) { return @() }
    $pendingFiles = @()

    foreach ($file in Get-ChildItem -LiteralPath $legacyDirectory -File -Force -ErrorAction SilentlyContinue) {
        $dateDirectory = Join-Path (Join-Path $ToolRoot 'reports') ($file.LastWriteTime.ToString('yyyyMMdd'))
        [IO.Directory]::CreateDirectory($dateDirectory) | Out-Null
        $legacyStem = [IO.Path]::GetFileNameWithoutExtension($file.Name)
        $legacyStem = [regex]::Replace($legacyStem, '[-_ ]+([A-Za-z0-9])', { param($match) $match.Groups[1].Value.ToUpperInvariant() })
        if ($legacyStem.Length -gt 0) { $legacyStem = $legacyStem.Substring(0, 1).ToUpperInvariant() + $legacyStem.Substring(1) }
        $legacyExtension = [IO.Path]::GetExtension($file.Name)
        $destination = Join-Path $dateDirectory ($legacyStem + $legacyExtension)
        try {
            if (Test-Path -LiteralPath $destination -PathType Leaf) {
                $legacyHash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256 -ErrorAction Stop).Hash
                $destinationHash = (Get-FileHash -LiteralPath $destination -Algorithm SHA256 -ErrorAction Stop).Hash
                if ($legacyHash -eq $destinationHash) {
                    [IO.File]::Delete($file.FullName)
                    continue
                }
                $destination = Join-Path $dateDirectory ('LegacyRoot' + $legacyStem + $legacyExtension)
                if (Test-Path -LiteralPath $destination) {
                    $destination = Join-Path $dateDirectory ('LegacyRoot' + [guid]::NewGuid().ToString('N') + $legacyStem + $legacyExtension)
                }
            }
            Move-Item -LiteralPath $file.FullName -Destination $destination -ErrorAction Stop
        }
        catch {
            $pendingFiles += $file.FullName
        }
    }

    if (@(Get-ChildItem -LiteralPath $legacyDirectory -Force -ErrorAction SilentlyContinue).Count -eq 0) {
        try { [IO.Directory]::Delete($legacyDirectory, $false) } catch { }
    }
    return $pendingFiles
}

function Initialize-DefenderLogger {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][string]$RunId,
        [Parameter(Mandatory = $true)][string]$Mode
    )

    $pendingLegacyFiles = @(Move-DefenderLegacyLoggerFiles -ToolRoot $ToolRoot)
    $reportsRoot = Join-Path $ToolRoot 'reports'
    $logDirectory = Join-Path $reportsRoot (Get-Date -Format 'yyyyMMdd')
    [System.IO.Directory]::CreateDirectory($logDirectory) | Out-Null
    $probePath = Join-Path $logDirectory ('.write-probe-{0}.tmp' -f [guid]::NewGuid().ToString('N'))
    try {
        [System.IO.File]::WriteAllText($probePath, '', (New-Object System.Text.UTF8Encoding($false)))
        [System.IO.File]::Delete($probePath)
    }
    catch {
        throw ('日志目录不可写，主程序未启动：{0}' -f $_.Exception.Message)
    }
    $script:DefenderLogger.ToolRoot = $ToolRoot
    $script:DefenderLogger.LogDirectory = $logDirectory
    $script:DefenderLogger.RunId = $RunId
    $script:DefenderLogger.Mode = $Mode
    $script:DefenderLogger.CurrentLogPath = Join-Path $logDirectory ('Run{0}Log.log' -f $RunId)
    $script:DefenderLogger.IsInitialized = $true

    $retentionMessages = @(Invoke-DefenderLogRetention -LogDirectory $reportsRoot)
    Write-DefenderLog -Level INFO -Component 'Logger' -Message ('运行日志初始化完成：{0}' -f $script:DefenderLogger.CurrentLogPath)
    foreach ($pendingFile in $pendingLegacyFiles) {
        Write-DefenderLog -Level WARN -Component 'Logger' -Message ('旧日志仍被其他进程占用，将在后续启动时重试迁移：{0}' -f $pendingFile)
    }
    foreach ($retentionMessage in $retentionMessages) {
        Write-DefenderLog -Component 'Logger' -Message $retentionMessage
    }
}

function ConvertTo-DefenderDisplayLogLine {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$Line,
        [Parameter(Mandatory = $true)][string]$Component,
        [switch]$ProjectAllPaths
    )

    if (-not $ProjectAllPaths -and $Component -notin @('MigrationAudit', 'SoftwareMoveAudit', 'Migration', 'DataMigration', 'UserDataMigration')) {
        return $Line
    }
    if ($Line.Contains('[完整路径请查看 reports 日志]')) { return $Line }

    $pathMatches = @([regex]::Matches($Line, '(?i)(?<drive>[a-z]):\\'))
    if ($pathMatches.Count -eq 0) { return $Line }

    $displayLine = $Line
    for ($index = $pathMatches.Count - 1; $index -ge 0; $index--) {
        $pathMatch = $pathMatches[$index]
        $pathStart = $pathMatch.Index
        $pathEnd = $displayLine.Length
        $nextPathSearchStart = $pathStart + $pathMatch.Length
        if ($nextPathSearchStart -lt $displayLine.Length) {
            $nextPath = [regex]::Match($displayLine.Substring($nextPathSearchStart), '(?i)[a-z]:\\')
            if ($nextPath.Success) {
                $pathEnd = $nextPathSearchStart + $nextPath.Index
            }
        }
        $pathRegion = $displayLine.Substring($pathStart, $pathEnd - $pathStart)
        $fieldBoundary = [regex]::Match($pathRegion, '\s+(?:source|target|path|location|root|destination|quarantine|backup|reason|status|bytes|files|exit|registryLocations)=', [System.Text.RegularExpressions.RegexOptions]::IgnoreCase)
        if ($fieldBoundary.Success) { $pathEnd = $pathStart + $fieldBoundary.Index }

        $pathText = $displayLine.Substring($pathStart, $pathEnd - $pathStart).TrimEnd()
        $relativePath = $pathText.Substring($pathMatch.Length).TrimEnd([char[]]@(' ', '.', ',', ';', ':', ')', ']', '}', '"', "'"))
        $pathSegments = @($relativePath -split '\\')
        $visiblePath = '{0}:\{1}' -f $pathMatch.Groups['drive'].Value.ToUpperInvariant(), $pathSegments[0]
        if ($pathSegments.Count -gt 1 -and -not [string]::IsNullOrWhiteSpace($pathSegments[1])) {
            $visiblePath += '\' + $pathSegments[1]
        }
        $displayLine = $displayLine.Substring(0, $pathStart) + $visiblePath + $displayLine.Substring($pathEnd)
    }
    return $displayLine + ' [完整路径请查看 reports 日志]'
}

function Write-DefenderLog {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][AllowEmptyString()][string]$Message,
        [ValidateSet('INFO', 'WARN', 'ERROR', 'DEBUG')][string]$Level = 'INFO',
        [string]$Component = 'Main',
        [switch]$ReportOnly
    )

    if (-not $script:DefenderLogger.IsInitialized) { return }
    foreach ($rawLine in ($Message -split "`r?`n")) {
        if ([string]::IsNullOrWhiteSpace($rawLine)) { continue }
        $timestamp = Get-Date -Format 'yyyy年MM月dd日 HH:mm:ss.fff'
        $line = '{0} [{1}] [{2}] {3}' -f $timestamp, $Level, $Component, $rawLine.TrimEnd()

        try {
            $currentSize = if (Test-Path -LiteralPath $script:DefenderLogger.CurrentLogPath -PathType Leaf) {
                (Get-Item -LiteralPath $script:DefenderLogger.CurrentLogPath -ErrorAction Stop).Length
            }
            else { 0 }
            $lineBytes = [Text.Encoding]::UTF8.GetByteCount($line + [Environment]::NewLine)
            if ($currentSize + $lineBytes -gt $script:DefenderLogger.MaxSegmentBytes) {
                Rotate-DefenderLogSegment
                $rotationLine = '{0} [INFO] [Logger] 日志达到 10 MiB，已轮转分段。' -f (Get-Date -Format 'yyyy年MM月dd日 HH:mm:ss.fff')
                [System.IO.File]::AppendAllText($script:DefenderLogger.CurrentLogPath, $rotationLine + [Environment]::NewLine, (New-Object System.Text.UTF8Encoding($false)))
                Write-Host $rotationLine
            }
            [System.IO.File]::AppendAllText($script:DefenderLogger.CurrentLogPath, $line + [Environment]::NewLine, (New-Object System.Text.UTF8Encoding($false)))
        }
        catch {
            $script:DefenderLogger.IsIncomplete = $true
            if (-not $script:DefenderLogger.WriteErrorReported) {
                $script:DefenderLogger.WriteErrorReported = $true
                try {
                    [Console]::Error.WriteLine('ERROR: 日志写入失败；业务会继续，但本次日志不完整。{0}' -f $_.Exception.Message)
                }
                catch { }
            }
        }

        if (-not $ReportOnly) {
            $displayLine = ConvertTo-DefenderDisplayLogLine -Line $line -Component $Component
            Write-Host $displayLine
        }
    }
}

function Get-DefenderLoggerIncomplete {
    [CmdletBinding()]
    param()

    return [bool]$script:DefenderLogger.IsIncomplete
}

Set-StrictMode -Version Latest

function Resolve-DefenderPath {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [switch]$RequireExisting
    )

    if ([string]::IsNullOrWhiteSpace($Path)) {
        throw 'Path must not be empty.'
    }

    $expandedPath = [Environment]::ExpandEnvironmentVariables($Path)
    try {
        $resolvedPath = [System.IO.Path]::GetFullPath($expandedPath)
    }
    catch {
        throw "Invalid path: $Path"
    }

    if ($RequireExisting -and -not (Test-Path -LiteralPath $resolvedPath)) {
        throw "Path does not exist: $resolvedPath"
    }

    return $resolvedPath
}

function Get-ComparableDefenderPath {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Path)

    return (Resolve-DefenderPath -Path $Path).TrimEnd([char[]]@([char]'\', [char]'/'))
}

function Test-DefenderPathWithinRoot {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$Candidate,
        [Parameter(Mandatory = $true)][string]$Root
    )

    $candidatePath = Get-ComparableDefenderPath -Path $Candidate
    $rootPath = Get-ComparableDefenderPath -Path $Root
    $prefix = $rootPath + [System.IO.Path]::DirectorySeparatorChar

    return $candidatePath.Equals($rootPath, [System.StringComparison]::OrdinalIgnoreCase) -or
        $candidatePath.StartsWith($prefix, [System.StringComparison]::OrdinalIgnoreCase)
}

function Test-DefenderProtectedPath {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Path)

    $protectedRoots = @(
        $env:windir,
        $env:ProgramFiles,
        ${env:ProgramFiles(x86)},
        (Join-Path $env:SystemDrive 'Windows')
    ) | Where-Object { -not [string]::IsNullOrWhiteSpace($_) } | Select-Object -Unique

    foreach ($protectedRoot in $protectedRoots) {
        if (Test-DefenderPathWithinRoot -Candidate $Path -Root $protectedRoot) {
            return $true
        }
    }

    return $false
}

function Test-DefenderReparsePoint {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Path)

    $item = Get-Item -LiteralPath $Path -Force -ErrorAction Stop
    return [bool]($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint)
}

function Test-DefenderTreeHasReparsePoint {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$RootPath)

    $pendingDirectories = New-Object System.Collections.Stack
    $pendingDirectories.Push((Resolve-DefenderPath -Path $RootPath -RequireExisting))

    while ($pendingDirectories.Count -gt 0) {
        $currentDirectory = [string]$pendingDirectories.Pop()
        foreach ($item in @(Get-ChildItem -LiteralPath $currentDirectory -Force -ErrorAction Stop)) {
            if (Test-DefenderReparsePoint -Path $item.FullName) {
                return $true
            }
            if ($item.PSIsContainer) {
                $pendingDirectories.Push($item.FullName)
            }
        }
    }

    return $false
}

function Get-DefenderSafeFiles {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$RootPath,
        [switch]$ReportOnly
    )

    $pendingDirectories = New-Object System.Collections.Stack
    $pendingDirectories.Push((Resolve-DefenderPath -Path $RootPath -RequireExisting))

    while ($pendingDirectories.Count -gt 0) {
        $currentDirectory = [string]$pendingDirectories.Pop()
        $items = @()
        try {
            $items = @(Get-ChildItem -LiteralPath $currentDirectory -Force -ErrorAction Stop)
        }
        catch {
            Write-DefenderLog -Level WARN -Component 'FileAudit' -Message ('无法枚举目录：path={0} reason={1}' -f $currentDirectory, $_.Exception.Message) -ReportOnly:$ReportOnly
            continue
        }
        foreach ($item in $items) {
            if (Test-DefenderReparsePoint -Path $item.FullName) {
                Write-DefenderLog -Level WARN -Component 'FileAudit' -Message ('安全规则跳过重解析项：{0}' -f $item.FullName) -ReportOnly:$ReportOnly
                continue
            }
            if ($item.PSIsContainer) {
                $pendingDirectories.Push($item.FullName)
                continue
            }
            Write-Output $item
        }
    }
}

function Ensure-DefenderDirectory {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Path)

    $resolvedPath = Resolve-DefenderPath -Path $Path
    if (-not (Test-Path -LiteralPath $resolvedPath)) {
        Write-DefenderLog -Component 'Directory' -Message ('开始创建目录：{0}' -f $resolvedPath)
        [System.IO.Directory]::CreateDirectory($resolvedPath) | Out-Null
        Write-DefenderLog -Component 'Directory' -Message ('目录创建完成：{0}' -f $resolvedPath)
    }
    return $resolvedPath
}

function New-DefenderRunId {
    [CmdletBinding()]
    param()

    return ('{0}P{1}{2}' -f (Get-Date -Format 'yyyyMMddHHmmssfff'), $PID, ([guid]::NewGuid().ToString('N').Substring(0, 6).ToUpperInvariant()))
}

function New-DefenderResult {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$Component,
        [Parameter(Mandatory = $true)][ValidateSet('Success', 'Partial', 'Skipped', 'Failure', 'Preview')][string]$Status,
        [Parameter(Mandatory = $true)][string]$Message,
        [object]$Data
    )

    return [pscustomobject][ordered]@{
        Component = $Component
        Status    = $Status
        Message   = $Message
        Data      = $Data
    }
}

function Test-DefenderAdministrator {
    [CmdletBinding()]
    param()

    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = New-Object Security.Principal.WindowsPrincipal($identity)
    return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Get-DefenderWindowsVersion {
    [CmdletBinding()]
    param()

    $ntKey = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
    $nt = Get-ItemProperty -Path $ntKey -ErrorAction SilentlyContinue

    $productName = ''
    $displayVersion = ''
    $releaseId = ''
    $currentBuild = ''
    $ubr = ''

    if ($null -ne $nt) {
        $productName = [string]$nt.ProductName
        $currentBuild = [string]$nt.CurrentBuildNumber
        $displayVersionProp = $nt.PSObject.Properties['DisplayVersion']
        if ($null -ne $displayVersionProp) { $displayVersion = [string]$displayVersionProp.Value }
        $releaseIdProp = $nt.PSObject.Properties['ReleaseId']
        if ($null -ne $releaseIdProp) { $releaseId = [string]$releaseIdProp.Value }
        $ubrProp = $nt.PSObject.Properties['UBR']
        if ($null -ne $ubrProp) { $ubr = [string]$ubrProp.Value }
    }

    if ([string]::IsNullOrWhiteSpace($productName)) {
        $productName = [string][Environment]::OSVersion.VersionString
    }

    $buildNumber = 0
    if (-not [string]::IsNullOrWhiteSpace($currentBuild)) {
        try { $buildNumber = [int]$currentBuild } catch { $buildNumber = 0 }
    }
    if ($buildNumber -eq 0) {
        $buildNumber = [Environment]::OSVersion.Version.Build
    }

    $isServer = [string]$productName -match 'Server'
    $isWindows10OrLater = $buildNumber -ge 10240
    $isWindows11OrLater = (-not $isServer) -and ($buildNumber -ge 22000)

    $versionLabel = $productName
    if (-not $isServer) {
        if ($isWindows11OrLater) { $versionLabel = 'Windows 11' }
        elseif ($isWindows10OrLater) { $versionLabel = 'Windows 10' }
    }

    return [pscustomobject][ordered]@{
        ProductName        = $productName
        DisplayVersion     = $displayVersion
        ReleaseId          = $releaseId
        BuildNumber        = $buildNumber
        Ubr                = $ubr
        VersionLabel       = $versionLabel
        IsServer           = $isServer
        IsWindows10OrLater = $isWindows10OrLater
        IsWindows11OrLater = $isWindows11OrLater
    }
}

function Get-DefenderAvailableBytes {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Path)

    $root = [System.IO.Path]::GetPathRoot((Resolve-DefenderPath -Path $Path))
    $drive = New-Object System.IO.DriveInfo($root)
    return [int64]$drive.AvailableFreeSpace
}

function Get-DefenderDirectoryByteCount {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [switch]$SummaryOnly
    )

    [Int64]$total = 0
    $fileCount = 0
    Get-DefenderSafeFiles -RootPath $Path -ReportOnly:$SummaryOnly | ForEach-Object {
        $file = $_
        if (-not $SummaryOnly) {
            Write-DefenderLog -Component 'FileAudit' -Message ('枚举文件：{0} ({1} bytes)' -f $file.FullName, $file.Length)
        }
        $total += [Int64]$file.Length
        $fileCount++
    }
    Write-DefenderLog -Component 'FileAudit' -Message ('目录文件计数完成：{0} files={1} bytes={2}' -f $Path, $fileCount, $total) -ReportOnly:$SummaryOnly
    return $total
}

function Get-DefenderFileManifest {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$RootPath)

    $resolvedRoot = Resolve-DefenderPath -Path $RootPath -RequireExisting
    $rootPrefix = (Get-ComparableDefenderPath -Path $resolvedRoot) + [System.IO.Path]::DirectorySeparatorChar
    $manifest = @()

    foreach ($file in @(Get-DefenderSafeFiles -RootPath $resolvedRoot | Sort-Object FullName)) {
        Write-DefenderLog -Component 'FileManifest' -Message ('计算文件校验值：{0}' -f $file.FullName)
        $relativePath = $file.FullName.Substring($rootPrefix.Length)
        $manifest += [pscustomobject][ordered]@{
            RelativePath = $relativePath
            Length       = [Int64]$file.Length
            Sha256       = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash
        }
    }
    return $manifest
}

function Test-DefenderFileManifestMatch {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][object[]]$Expected,
        [Parameter(Mandatory = $true)][object[]]$Actual
    )

    if ($Expected.Count -ne $Actual.Count) {
        return $false
    }

    $actualByPath = @{}
    foreach ($actualItem in $Actual) {
        $actualByPath[$actualItem.RelativePath] = $actualItem
    }

    foreach ($expectedItem in $Expected) {
        if (-not $actualByPath.ContainsKey($expectedItem.RelativePath)) {
            Write-DefenderLog -Level ERROR -Component 'FileManifest' -Message ('校验缺少目标文件：{0}' -f $expectedItem.RelativePath)
            return $false
        }
        $actualItem = $actualByPath[$expectedItem.RelativePath]
        if ($expectedItem.Length -ne $actualItem.Length -or $expectedItem.Sha256 -ne $actualItem.Sha256) {
            Write-DefenderLog -Level ERROR -Component 'FileManifest' -Message ('文件校验不匹配：{0}' -f $expectedItem.RelativePath)
            return $false
        }
        Write-DefenderLog -Component 'FileManifest' -Message ('文件校验通过：{0}' -f $expectedItem.RelativePath)
    }
    return $true
}

function Get-DefenderRedactedPath {
    [CmdletBinding()]
    param([AllowNull()][string]$Path)

    if ([string]::IsNullOrWhiteSpace($Path)) {
        return $Path
    }

    $expandedPath = [Environment]::ExpandEnvironmentVariables($Path)
    $userProfile = [Environment]::ExpandEnvironmentVariables($env:USERPROFILE)
    if (-not [string]::IsNullOrWhiteSpace($userProfile) -and
        $expandedPath.StartsWith($userProfile, [System.StringComparison]::OrdinalIgnoreCase)) {
        return '<USERPROFILE>' + $expandedPath.Substring($userProfile.Length)
    }

    return ($expandedPath -replace '^[A-Za-z]:\\Users\\[^\\]+', '<USERPROFILE>')
}

function Get-DefenderConfiguration {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][string]$Name,
        [string]$ConfigDirectory
    )

    $candidateDirectories = @()
    if (-not [string]::IsNullOrWhiteSpace($ConfigDirectory)) {
        $candidateDirectories += Resolve-DefenderPath -Path $ConfigDirectory -RequireExisting
    }
    $candidateDirectories += (Join-Path $ToolRoot 'configs')
    $candidateDirectories += (Join-Path $ToolRoot 'config')

    foreach ($directory in $candidateDirectories | Select-Object -Unique) {
        $configPath = Join-Path $directory $Name
        if (Test-Path -LiteralPath $configPath) {
            Write-DefenderLog -Component 'Configuration' -Message ('读取配置文件：{0}' -f $configPath)
            return (Get-Content -LiteralPath $configPath -Raw -Encoding UTF8 | ConvertFrom-Json)
        }
    }

    $embeddedConfigurationVariable = Get-Variable -Name EmbeddedDefenderConfigurations -Scope Script -ErrorAction SilentlyContinue
    if ($null -ne $embeddedConfigurationVariable -and
        $embeddedConfigurationVariable.Value.ContainsKey($Name)) {
        $encoded = [string]$embeddedConfigurationVariable.Value[$Name]
        Write-DefenderLog -Component 'Configuration' -Message ('读取内置配置：{0}' -f $Name)
        $json = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($encoded))
        return ($json | ConvertFrom-Json)
    }

    throw "Configuration file is unavailable: $Name"
}

Set-StrictMode -Version Latest

function ConvertTo-DefenderReportValue {
    [CmdletBinding()]
    param([AllowNull()][object]$Value)

    if ($null -eq $Value) {
        return $null
    }

    if ($Value -is [string]) {
        return (Get-DefenderRedactedPath -Path $Value)
    }

    if ($Value -is [System.Collections.IDictionary]) {
        $copy = [ordered]@{}
        foreach ($key in $Value.Keys) {
            $copy[$key] = ConvertTo-DefenderReportValue -Value $Value[$key]
        }
        return [pscustomobject]$copy
    }

    if ($Value -is [System.Collections.IEnumerable] -and -not ($Value -is [string])) {
        $items = @()
        foreach ($item in $Value) {
            $items += ConvertTo-DefenderReportValue -Value $item
        }
        return $items
    }

    if ($Value -is [psobject] -and -not ($Value -is [ValueType])) {
        $copy = [ordered]@{}
        foreach ($property in $Value.PSObject.Properties) {
            $copy[$property.Name] = ConvertTo-DefenderReportValue -Value $property.Value
        }
        return [pscustomobject]$copy
    }

    return $Value
}

function ConvertTo-DefenderMarkdownSummary {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][object]$RunData)

    $lines = @(
        '# Defender maintenance report',
        '',
        "- Run ID: $($RunData.RunId)",
        "- Mode: $($RunData.Mode)",
        "- Status: $($RunData.Status)",
        "- Started: $($RunData.StartedAt)",
        "- Finished: $($RunData.FinishedAt)",
        ''
    )

    foreach ($result in @($RunData.Results)) {
        $lines += "## $($result.Component)"
        $lines += ''
        $lines += "- Status: $($result.Status)"
        $lines += "- Message: $($result.Message)"
        if ($null -ne $result.Data) {
            $dataJson = $result.Data | ConvertTo-Json -Depth 8 -Compress
            $lines += ('- Data: `' + $dataJson + '`')
        }
        $lines += ''
    }

    return ($lines -join [Environment]::NewLine)
}

function Write-DefenderRunReport {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][object]$RunData
    )

    $reportsRoot = Ensure-DefenderDirectory -Path (Join-Path (Join-Path $ToolRoot 'reports') ([datetime]::Parse($RunData.StartedAt).ToString('yyyyMMdd')))
    $jsonPath = Join-Path $reportsRoot ('Run{0}{1}.json' -f $RunData.RunId, $RunData.Mode)
    $markdownPath = Join-Path $reportsRoot ('Run{0}{1}.md' -f $RunData.RunId, $RunData.Mode)
    $safeRunData = ConvertTo-DefenderReportValue -Value $RunData

    Write-DefenderLog -Component 'Report' -Message ('写入 JSON 报告：{0}' -f $jsonPath)
    $safeRunData | ConvertTo-Json -Depth 16 | Set-Content -LiteralPath $jsonPath -Encoding UTF8
    Write-DefenderLog -Component 'Report' -Message ('写入 Markdown 报告：{0}' -f $markdownPath)
    (ConvertTo-DefenderMarkdownSummary -RunData $safeRunData) | Set-Content -LiteralPath $markdownPath -Encoding UTF8

    return [pscustomobject][ordered]@{
        JsonPath     = $jsonPath
        MarkdownPath = $markdownPath
    }
}

function Write-DefenderApplicationsCsv {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][string]$RunId,
        [Parameter(Mandatory = $true)][object[]]$Applications
    )

    $reportsRoot = Ensure-DefenderDirectory -Path (Join-Path (Join-Path $ToolRoot 'reports') $RunId.Substring(0, 8))
    $csvPath = Join-Path $reportsRoot ('Applications{0}.csv' -f $RunId)
    Write-DefenderLog -Component 'Report' -Message ('写入应用清单 CSV：{0} rows={1}' -f $csvPath, $Applications.Count)
    $safeRows = @()

    foreach ($application in $Applications) {
        $safeRows += [pscustomobject][ordered]@{
            Name           = $application.Name
            Publisher      = $application.Publisher
            Version        = $application.Version
            InstallLocation = Get-DefenderRedactedPath -Path $application.InstallLocation
            Classification = $application.Classification
            Acknowledged   = $application.Acknowledged
        }
    }

    $safeRows | Export-Csv -LiteralPath $csvPath -NoTypeInformation -Encoding UTF8
    return $csvPath
}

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

Set-StrictMode -Version Latest

function Test-DefenderManagementCommandIsWrite {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Command)

    return $Command -in @('CollectDiagnostics', 'RestoreQuarantine', 'RemoveDefinitions', 'EnableAntivirus')
}

function New-DefenderManagementArguments {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)]
        [ValidateSet('CheckExclusion', 'ValidateMapsConnection', 'TrustCheck', 'ListDynamicSignatures', 'ListCustomAsr', 'DisplayEcsConnection', 'ListQuarantine', 'Osca', 'CollectDiagnostics', 'RestoreQuarantine', 'RemoveDefinitions', 'EnableAntivirus')]
        [string]$Command,

        [string]$TargetPath,
        [string]$ThreatName,
        [switch]$RestoreAll,
        [string]$RestoreLocation,
        [ValidateSet('All', 'DynamicSignatures', 'Engine')][string]$DefinitionAction,
        [switch]$DlpTrace,
        [string]$SupportLogLocation
    )

    switch ($Command) {
        'CheckExclusion' {
            if ([string]::IsNullOrWhiteSpace($TargetPath)) {
                throw '-TargetPath is required for CheckExclusion.'
            }
            return @('-CheckExclusion', '-Path', (Resolve-DefenderPath -Path $TargetPath))
        }
        'ValidateMapsConnection' {
            return @('-ValidateMapsConnection')
        }
        'TrustCheck' {
            if ([string]::IsNullOrWhiteSpace($TargetPath)) {
                throw '-TargetPath is required for TrustCheck.'
            }
            return @('-TrustCheck', '-File', (Resolve-DefenderPath -Path $TargetPath -RequireExisting))
        }
        'ListDynamicSignatures' {
            return @('-ListAllDynamicSignatures')
        }
        'ListCustomAsr' {
            return @('-ListCustomASR')
        }
        'DisplayEcsConnection' {
            return @('-DisplayECSConnection')
        }
        'ListQuarantine' {
            return @('-Restore', '-ListAll')
        }
        'Osca' {
            return @('-OSCA')
        }
        'CollectDiagnostics' {
            $arguments = @('-GetFiles')
            if ($DlpTrace) {
                $arguments += @('-DlpTrace')
            }
            if (-not [string]::IsNullOrWhiteSpace($SupportLogLocation)) {
                $arguments += @('-SupportLogLocation', (Resolve-DefenderPath -Path $SupportLogLocation))
            }
            return $arguments
        }
        'RestoreQuarantine' {
            if ([string]::IsNullOrWhiteSpace($ThreatName) -and [string]::IsNullOrWhiteSpace($TargetPath)) {
                throw 'RestoreQuarantine requires -ThreatName or -TargetPath (the quarantined file path).'
            }
            if (-not [string]::IsNullOrWhiteSpace($ThreatName) -and -not [string]::IsNullOrWhiteSpace($TargetPath)) {
                throw 'RestoreQuarantine accepts either -ThreatName or -TargetPath, not both.'
            }
            $arguments = @('-Restore')
            if (-not [string]::IsNullOrWhiteSpace($ThreatName)) {
                $arguments += @('-Name', $ThreatName)
                if ($RestoreAll) {
                    $arguments += @('-All')
                }
            }
            else {
                $arguments += @('-FilePath', $TargetPath)
            }
            if (-not [string]::IsNullOrWhiteSpace($RestoreLocation)) {
                $arguments += @('-Path', (Resolve-DefenderPath -Path $RestoreLocation))
            }
            return $arguments
        }
        'RemoveDefinitions' {
            $arguments = @('-RemoveDefinitions')
            if (-not [string]::IsNullOrWhiteSpace($DefinitionAction)) {
                $arguments += @('-' + $DefinitionAction)
            }
            return $arguments
        }
        'EnableAntivirus' {
            return @('-WdEnable')
        }
    }
}

function Invoke-DefenderManagementCommand {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)]
        [ValidateSet('CheckExclusion', 'ValidateMapsConnection', 'TrustCheck', 'ListDynamicSignatures', 'ListCustomAsr', 'DisplayEcsConnection', 'ListQuarantine', 'Osca', 'CollectDiagnostics', 'RestoreQuarantine', 'RemoveDefinitions', 'EnableAntivirus')]
        [string]$Command,

        [string]$TargetPath,
        [string]$ThreatName,
        [switch]$RestoreAll,
        [string]$RestoreLocation,
        [ValidateSet('All', 'DynamicSignatures', 'Engine')][string]$DefinitionAction,
        [switch]$DlpTrace,
        [string]$SupportLogLocation,
        [switch]$Apply
    )

    if ((Test-DefenderManagementCommandIsWrite -Command $Command) -and -not $Apply) {
        return New-DefenderResult -Component 'DefenderManage' -Status 'Failure' -Message "The '$Command' command modifies Defender state and requires -Apply with the confirmation phrase." -Data $null
    }

    $mpCmdRunPath = Get-DefenderMpCmdRunPath
    if ([string]::IsNullOrWhiteSpace($mpCmdRunPath)) {
        return New-DefenderResult -Component 'DefenderManage' -Status 'Failure' -Message 'MpCmdRun.exe could not be located.' -Data $null
    }

    try {
        $arguments = New-DefenderManagementArguments -Command $Command -TargetPath $TargetPath -ThreatName $ThreatName -RestoreAll:$RestoreAll -RestoreLocation $RestoreLocation -DefinitionAction $DefinitionAction -DlpTrace:$DlpTrace -SupportLogLocation $SupportLogLocation
    }
    catch {
        return New-DefenderResult -Component 'DefenderManage' -Status 'Failure' -Message $_.Exception.Message -Data $null
    }

    $execution = Invoke-DefenderCommand -ExecutablePath $mpCmdRunPath -Arguments $arguments -Operation ('Defender management: {0}' -f $Command)
    $status = if ($execution.ExitCode -eq 0) { 'Success' } else { 'Failure' }
    $message = if ($status -eq 'Success') { "Defender command '$Command' completed successfully." } else { "Defender command '$Command' returned exit code $($execution.ExitCode)." }

    return New-DefenderResult -Component 'DefenderManage' -Status $status -Message $message -Data ([pscustomobject][ordered]@{
        Command      = $Command
        TargetPath   = $TargetPath
        ThreatName   = $ThreatName
        RestoreAll   = [bool]$RestoreAll
        MpCmdRunPath = Get-DefenderRedactedPath -Path $mpCmdRunPath
        ExitCode     = $execution.ExitCode
        Output       = $execution.Output
    })
}

Set-StrictMode -Version Latest

# 移植自 BaguetteAV (https://github.com/baguette168/BaguetteAV, MIT License)
# 将 BaguetteAV 基于 libclamav 的扫描能力，改写为对 clamscan.exe / clamdscan.exe
# (ClamAV, GPL v2) 命令行工具的封装。全盘扫描对应 BaguetteAV 的 C:\Users 递归扫描。

$script:ClamAVToolRoot = $null

function Set-DefenderClamAVToolRoot {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ToolRoot)

    $script:ClamAVToolRoot = $ToolRoot
}

function Get-DefenderBundledClamAVDirectory {
    [CmdletBinding()]
    param()

    $candidates = @()
    if (-not [string]::IsNullOrWhiteSpace($script:ClamAVToolRoot)) {
        $candidates += Join-Path $script:ClamAVToolRoot 'runtimes\clamAv'
    }
    if (-not [string]::IsNullOrWhiteSpace($PSScriptRoot)) {
        $candidates += Join-Path $PSScriptRoot '..\..\runtimes\clamAv'
    }

    foreach ($candidate in ($candidates | Select-Object -Unique)) {
        if (Test-Path -LiteralPath (Join-Path $candidate 'clamscan.exe') -PathType Leaf) {
            return $candidate
        }
        $activeVersionPath = Join-Path $candidate 'ActiveVersion.txt'
        if (Test-Path -LiteralPath $activeVersionPath -PathType Leaf) {
            $activeVersion = (Get-Content -LiteralPath $activeVersionPath -Raw -ErrorAction SilentlyContinue).Trim()
            if ($activeVersion -match '^\d+\.\d+\.\d+$') {
                $versionDirectory = Join-Path $candidate (Join-Path 'versions' $activeVersion)
                if (Test-Path -LiteralPath (Join-Path $versionDirectory 'clamscan.exe') -PathType Leaf) { return $versionDirectory }
            }
        }
        if (Test-Path -LiteralPath (Join-Path $candidate 'clamscan.exe') -PathType Leaf) {
            return $candidate
        }
    }

    return $null
}

function Get-DefenderClamAVLatestLtsRelease {
    [CmdletBinding()]
    param()

    $releaseUri = 'https://api.github.com/repos/Cisco-Talos/clamav/releases?per_page=100'
    Write-DefenderLog -Component 'ClamAVRuntimeUpdate' -Message ('查询 ClamAV 官方稳定版本发布列表：{0}' -f $releaseUri)
    $releaseResponse = Invoke-RestMethod -Uri $releaseUri -Headers @{ 'User-Agent' = 'antiDefender' } -TimeoutSec 30 -ErrorAction Stop
    $releases = @($releaseResponse)
    $ltsReleases = @($releases | Where-Object {
        -not $_.prerelease -and [string]$_.tag_name -match '^clamav-(\d+\.\d+\.\d+)$'
    } | ForEach-Object {
        $versionText = [regex]::Match([string]$_.tag_name, '^clamav-(\d+\.\d+\.\d+)$').Groups[1].Value
        [pscustomobject]@{ Version = [version]$versionText; Release = $_ }
    } | Sort-Object -Property Version -Descending)
    if ($ltsReleases.Count -eq 0) { throw 'ClamAV official releases did not contain a stable package.' }

    $selected = $ltsReleases[0]
    $binaryName = 'clamav-{0}.win.x64.zip' -f $selected.Version
    $sourceName = 'clamav-{0}.tar.gz' -f $selected.Version
    $binaryAsset = @($selected.Release.assets | Where-Object { $_.name -eq $binaryName } | Select-Object -First 1)[0]
    $sourceAsset = @($selected.Release.assets | Where-Object { $_.name -eq $sourceName } | Select-Object -First 1)[0]
    if ($null -eq $binaryAsset -or $null -eq $sourceAsset) { throw "Official ClamAV $($selected.Version) release is missing its Windows x64 binary or matching source archive." }
    if ([string]$binaryAsset.digest -notmatch '^sha256:([0-9a-fA-F]{64})$') { throw "Official ClamAV $($selected.Version) release has no SHA-256 digest for $binaryName." }
    $binaryHash = $Matches[1].ToLowerInvariant()
    if ([string]$sourceAsset.digest -notmatch '^sha256:([0-9a-fA-F]{64})$') { throw "Official ClamAV $($selected.Version) release has no SHA-256 digest for $sourceName." }
    $sourceHash = $Matches[1].ToLowerInvariant()
    return [pscustomobject][ordered]@{
        Version = $selected.Version.ToString()
        BinaryName = $binaryName
        BinaryUri = [string]$binaryAsset.browser_download_url
        BinarySha256 = $binaryHash
        SourceName = $sourceName
        SourceUri = [string]$sourceAsset.browser_download_url
        SourceSha256 = $sourceHash
        ReleaseUrl = [string]$selected.Release.html_url
    }
}

function Copy-DefenderClamAVArchiveEntry {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][object]$Entry,
        [Parameter(Mandatory = $true)][string]$Destination
    )

    $destinationDirectory = Split-Path -Parent $Destination
    [IO.Directory]::CreateDirectory($destinationDirectory) | Out-Null
    $inputStream = $Entry.Open()
    try {
        $outputStream = [IO.File]::Open($Destination, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
        try { $inputStream.CopyTo($outputStream) } finally { $outputStream.Dispose() }
    }
    finally { $inputStream.Dispose() }
}

function Install-DefenderClamAVRuntimeRelease {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][object]$Release,
        [Parameter(Mandatory = $true)][string]$RuntimeRoot
    )

    $downloads = Join-Path $script:ClamAVToolRoot 'downloads'
    [IO.Directory]::CreateDirectory($downloads) | Out-Null
    $stamp = [guid]::NewGuid().ToString('N').ToUpperInvariant()
    $versionToken = $Release.Version.Replace('.', '')
    $binaryArchive = Join-Path $downloads ('ClamAv{0}WinX64.zip' -f $versionToken)
    $sourceArchive = Join-Path $downloads ('ClamAv{0}Source.tar.gz' -f $versionToken)
    $staging = Join-Path $downloads ('ClamAvStaging{0}{1}' -f $versionToken, $stamp)
    $destination = $RuntimeRoot

    Write-DefenderLog -Component 'ClamAVRuntimeUpdate' -Message ('下载官方 ClamAV 二进制包：version={0} uri={1}' -f $Release.Version, $Release.BinaryUri)
    if ((Test-Path -LiteralPath $binaryArchive -PathType Leaf) -and (Get-FileHash -LiteralPath $binaryArchive -Algorithm SHA256).Hash.ToLowerInvariant() -ne $Release.BinarySha256) { Remove-Item -LiteralPath $binaryArchive -Force }
    if (-not (Test-Path -LiteralPath $binaryArchive -PathType Leaf)) { Invoke-WebRequest -Uri $Release.BinaryUri -OutFile $binaryArchive -UseBasicParsing -TimeoutSec 300 -ErrorAction Stop }
    $actualBinaryHash = (Get-FileHash -LiteralPath $binaryArchive -Algorithm SHA256 -ErrorAction Stop).Hash.ToLowerInvariant()
    if ($actualBinaryHash -ne $Release.BinarySha256) { throw "ClamAV binary SHA-256 mismatch: expected=$($Release.BinarySha256) actual=$actualBinaryHash" }

    Write-DefenderLog -Component 'ClamAVRuntimeUpdate' -Message ('下载匹配的官方源码归档：version={0} uri={1}' -f $Release.Version, $Release.SourceUri)
    if ((Test-Path -LiteralPath $sourceArchive -PathType Leaf) -and (Get-FileHash -LiteralPath $sourceArchive -Algorithm SHA256).Hash.ToLowerInvariant() -ne $Release.SourceSha256) { Remove-Item -LiteralPath $sourceArchive -Force }
    if (-not (Test-Path -LiteralPath $sourceArchive -PathType Leaf)) { Invoke-WebRequest -Uri $Release.SourceUri -OutFile $sourceArchive -UseBasicParsing -TimeoutSec 300 -ErrorAction Stop }
    $actualSourceHash = (Get-FileHash -LiteralPath $sourceArchive -Algorithm SHA256 -ErrorAction Stop).Hash.ToLowerInvariant()
    if ($actualSourceHash -ne $Release.SourceSha256) { throw "ClamAV source SHA-256 mismatch: expected=$($Release.SourceSha256) actual=$actualSourceHash" }

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Directory]::CreateDirectory($staging) | Out-Null
    $zip = [IO.Compression.ZipFile]::OpenRead($binaryArchive)
    try {
        $rootPrefix = 'clamav-{0}.win.x64/' -f $Release.Version
        foreach ($entry in $zip.Entries) {
            if (-not $entry.FullName.StartsWith($rootPrefix, [StringComparison]::OrdinalIgnoreCase)) { continue }
            $relative = $entry.FullName.Substring($rootPrefix.Length)
            $include = ($relative -match '^[^/]+\.dll$') -or ($relative -in @('clamscan.exe','freshclam.exe','COPYING.txt','certs/clamav.crt')) -or ($relative -match '^COPYING/[^/]+$') -or ($relative -eq 'conf_examples/freshclam.conf.sample')
            if (-not $include -or [string]::IsNullOrWhiteSpace($relative)) { continue }
            $relativeWindows = $relative.Replace('/', '\')
            $relativeWindows = $relativeWindows -replace '^COPYING\\', 'copying\' -replace '^conf_examples\\', 'confExamples\'
            $target = Join-Path $staging $relativeWindows
            $fullTarget = [IO.Path]::GetFullPath($target)
            $fullStaging = [IO.Path]::GetFullPath($staging).TrimEnd('\') + '\'
            if (-not $fullTarget.StartsWith($fullStaging, [StringComparison]::OrdinalIgnoreCase)) { throw "ClamAV archive entry escaped staging root: $relative" }
            Copy-DefenderClamAVArchiveEntry -Entry $entry -Destination $target
        }
    }
    finally { $zip.Dispose() }

    Set-Content -LiteralPath (Join-Path $staging 'Version.txt') -Value $Release.Version -Encoding ASCII
    @(
        'ClamAV official Windows x64 LTS runtime',
        ('Version: {0}' -f $Release.Version),
        ('Binary source: {0}' -f $Release.BinaryUri),
        ('Binary SHA-256: {0}' -f $Release.BinarySha256),
        ('Corresponding source: downloads\ClamAv{0}Source.tar.gz' -f $versionToken),
        ('Source SHA-256: {0}' -f $Release.SourceSha256),
        'License: GNU General Public License v2.0; retain COPYING.txt and COPYING/. with the matching source archive.'
    ) | Set-Content -LiteralPath (Join-Path $staging 'ThirdPartyNotices.txt') -Encoding UTF8

    $requiredAssets = @('clamscan.exe','freshclam.exe','COPYING.txt')
    if ([version]$Release.Version -ge [version]'1.5.0') { $requiredAssets += 'certs\clamav.crt' }
    foreach ($required in $requiredAssets) {
        if (-not (Test-Path -LiteralPath (Join-Path $staging $required) -PathType Leaf)) { throw "Required ClamAV runtime asset was not extracted: $required" }
    }
    $stagedVersionCheck = Invoke-DefenderCommand -ExecutablePath (Join-Path $staging 'clamscan.exe') -Arguments @('--version') -Operation ('ClamAV staged runtime validation {0}' -f $Release.Version)
    if ($stagedVersionCheck.ExitCode -ne 0 -or $stagedVersionCheck.Output -notmatch ('(?i)ClamAV\s+' + [regex]::Escape($Release.Version))) {
        throw "Downloaded ClamAV package did not report expected version $($Release.Version)."
    }
    Set-Content -LiteralPath (Join-Path $staging 'ActiveVersion.txt') -Value $Release.Version -Encoding ASCII
    $layoutModule = Join-Path $script:ClamAVToolRoot 'scripts\modules\RuntimeLayout.psm1'
    Import-Module -Name $layoutModule -Force -ErrorAction Stop
    Publish-AntiDefenderVerifiedRuntime -ToolRoot $script:ClamAVToolRoot -Module 'clamAv' -StagePath $staging | Out-Null
    Write-DefenderLog -Component 'ClamAVRuntimeUpdate' -Message ('ClamAV 官方运行时已更新并切换：version={0} path={1}' -f $Release.Version, $destination)
    return $destination
}

function Clear-DefenderClamAVOldDownloadCache {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][object]$Release)

    $cacheModulePath = Join-Path $script:ClamAVToolRoot 'scripts\modules\DownloadCache.psm1'
    Import-Module -Name $cacheModulePath -Force -ErrorAction Stop
    $versionToken = $Release.Version.Replace('.', '')
    $keepPaths = @(
        (Join-Path $script:ClamAVToolRoot ('downloads\ClamAv{0}WinX64.zip' -f $versionToken)),
        (Join-Path $script:ClamAVToolRoot ('downloads\ClamAv{0}Source.tar.gz' -f $versionToken))
    )
    $result = Clear-AntiDefenderOldDownloadCache -ToolRoot $script:ClamAVToolRoot -Component 'ClamAV' -FilePatterns @('ClamAv*WinX64.zip', 'ClamAv*Source.tar.gz') -KeepPaths $keepPaths
    Write-DefenderLog -Component 'ClamAVRuntimeUpdate' -Message ('ClamAV 下载归档已保留：count={0}' -f $result.Skipped)
    return $result
}

function Invoke-DefenderClamAVRuntimeUpdate {
    [CmdletBinding()]
    param()

    if ([string]::IsNullOrWhiteSpace($script:ClamAVToolRoot)) {
        return New-DefenderResult -Component 'ClamAVRuntimeUpdate' -Status 'Failure' -Message '未设置软件目录，无法检查 ClamAV 官方运行时。' -Data $null
    }
    $runtimeRoot = Join-Path $script:ClamAVToolRoot 'runtimes\clamAv'
    try {
        Write-DefenderLog -Component 'ClamAVRuntimeUpdate' -Message '开始检查 ClamAV 官方 1.4 LTS Windows x64 运行包。'
        $release = Get-DefenderClamAVLatestLtsRelease
        $currentDirectory = Get-DefenderBundledClamAVDirectory
        $currentVersionPath = Join-Path $runtimeRoot 'ActiveVersion.txt'
        $currentVersion = if (Test-Path -LiteralPath $currentVersionPath -PathType Leaf) { (Get-Content -LiteralPath $currentVersionPath -Raw).Trim() } else { '' }
        if ([string]::IsNullOrWhiteSpace($currentVersion) -and $currentDirectory) {
            $versionExecution = Invoke-DefenderCommand -ExecutablePath (Join-Path $currentDirectory 'clamscan.exe') -Arguments @('--version') -Operation 'ClamAV bundled version check'
            $versionMatch = [regex]::Match([string]$versionExecution.Output, '(?i)ClamAV\s+(\d+\.\d+\.\d+)')
            if ($versionMatch.Success) { $currentVersion = $versionMatch.Groups[1].Value }
        }
        if ($currentVersion -eq $release.Version -and $currentDirectory -and (Test-Path -LiteralPath (Join-Path $currentDirectory 'freshclam.exe') -PathType Leaf)) {
            # The build-time bundled runtime records its version in ActiveVersion.txt
            # and ThirdPartyNotices.txt; Version.txt is only added by runtime updates.
            $requiredFiles = @('clamscan.exe', 'freshclam.exe', 'COPYING.txt', 'ThirdPartyNotices.txt')
            if ([version]$release.Version -ge [version]'1.5.0') { $requiredFiles += 'certs\clamav.crt' }
            $runtimeComplete = @($requiredFiles | Where-Object { -not (Test-Path -LiteralPath (Join-Path $currentDirectory $_) -PathType Leaf) }).Count -eq 0
            $versionMetadataPath = Join-Path $currentDirectory 'Version.txt'
            if ($runtimeComplete -and (Test-Path -LiteralPath $versionMetadataPath -PathType Leaf)) {
                $runtimeComplete = (Get-Content -LiteralPath $versionMetadataPath -Raw -ErrorAction SilentlyContinue).Trim() -eq $release.Version
            }
            if ($runtimeComplete) {
                $versionExecution = Invoke-DefenderCommand -ExecutablePath (Join-Path $currentDirectory 'clamscan.exe') -Arguments @('--version') -Operation 'ClamAV installed runtime validation'
                $runtimeComplete = $versionExecution.ExitCode -eq 0 -and $versionExecution.Output -match ('(?i)ClamAV\s+' + [regex]::Escape($release.Version))
            }
            if ($runtimeComplete) {
                Clear-DefenderClamAVOldDownloadCache -Release $release | Out-Null
                Write-DefenderLog -Component 'ClamAVRuntimeUpdate' -Message ('ClamAV 官方运行时已是最新稳定版：version={0}' -f $currentVersion)
                return New-DefenderResult -Component 'ClamAVRuntimeUpdate' -Status 'Success' -Message ('ClamAV official runtime is current: {0}.' -f $currentVersion) -Data ([pscustomobject][ordered]@{ CurrentVersion = $currentVersion; LatestVersion = $release.Version; ReleaseUrl = $release.ReleaseUrl; RuntimePath = $currentDirectory })
            }
            Write-DefenderLog -Level WARN -Component 'ClamAVRuntimeUpdate' -Message '本地 ClamAV 运行包不完整，重新下载并安装同版本。'
        }
        Write-DefenderLog -Component 'ClamAVRuntimeUpdate' -Message ('发现 ClamAV 运行包需要更新：current={0} latest={1}' -f $(if ($currentVersion) { $currentVersion } else { 'unknown' }), $release.Version)
        $installedPath = Install-DefenderClamAVRuntimeRelease -Release $release -RuntimeRoot $runtimeRoot
        Clear-DefenderClamAVOldDownloadCache -Release $release | Out-Null
        return New-DefenderResult -Component 'ClamAVRuntimeUpdate' -Status 'Success' -Message ('ClamAV official LTS runtime updated to {0}.' -f $release.Version) -Data ([pscustomobject][ordered]@{ PreviousVersion = $currentVersion; CurrentVersion = $release.Version; ReleaseUrl = $release.ReleaseUrl; RuntimePath = $installedPath })
    }
    catch {
        Write-DefenderLog -Level ERROR -Component 'ClamAVRuntimeUpdate' -Message ('ClamAV 官方运行时检查/更新失败：{0}' -f $_.Exception.Message)
        return New-DefenderResult -Component 'ClamAVRuntimeUpdate' -Status 'Failure' -Message ('ClamAV official runtime update failed: {0}' -f $_.Exception.Message) -Data ([pscustomobject][ordered]@{ RuntimeRoot = $runtimeRoot })
    }
}

function Get-DefenderClamAVDataDirectory {
    [CmdletBinding()]
    param()

    if ([string]::IsNullOrWhiteSpace($script:ClamAVToolRoot)) {
        Write-DefenderLog -Level ERROR -Component 'ClamAV' -Message '未设置软件目录，无法创建本地病毒库目录。'
        return $null
    }

    $candidate = Join-Path $script:ClamAVToolRoot 'databases\clamAv\current'
    try {
        [System.IO.Directory]::CreateDirectory($candidate) | Out-Null
        return $candidate
    }
    catch {
        Write-DefenderLog -Level ERROR -Component 'ClamAV' -Message ('软件目录中的病毒库目录不可写：path={0} reason={1}' -f $candidate, $_.Exception.Message)
        return $null
    }
}

function Test-DefenderClamAVDatabaseReady {
    [CmdletBinding()]
    param([string]$DatabasePath)

    if ([string]::IsNullOrWhiteSpace($DatabasePath) -or -not (Test-Path -LiteralPath $DatabasePath -PathType Container)) {
        return $false
    }
    foreach ($databaseFile in @('main.cvd', 'main.cld', 'daily.cvd', 'daily.cld', 'bytecode.cvd', 'bytecode.cld')) {
        $databasePath = Join-Path $DatabasePath $databaseFile
        if (-not (Test-Path -LiteralPath $databasePath -PathType Leaf)) { continue }
        try {
            if ((Get-Item -LiteralPath $databasePath -ErrorAction Stop).Length -gt 0) { return $true }
        }
        catch { continue }
    }
    return $false
}

function Get-DefenderClamAVLocalScanStatus {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ToolRoot)

    Set-DefenderClamAVToolRoot -ToolRoot $ToolRoot
    $scannerPath = Get-DefenderClamAVScannerPath
    $databasePath = Join-Path $ToolRoot 'databases\clamAv\current'
    $databaseReady = Test-DefenderClamAVDatabaseReady -DatabasePath $databasePath
    $missing = [System.Collections.Generic.List[string]]::new()
    $scannerReady = $false
    if (-not [string]::IsNullOrWhiteSpace($scannerPath) -and (Test-Path -LiteralPath $scannerPath -PathType Leaf)) {
        try { $scannerReady = (Get-Item -LiteralPath $scannerPath -ErrorAction Stop).Length -gt 0 } catch { }
    }
    if (-not $scannerReady) {
        $missing.Add('ClamAV 扫描器')
    }
    if (-not $databaseReady) {
        $missing.Add('ClamAV 本地病毒签名库')
    }

    return [pscustomobject][ordered]@{
        IsReady = ($missing.Count -eq 0)
        ScannerPath = $scannerPath
        DatabasePath = $databasePath
        DatabaseReady = $databaseReady
        MissingRequirements = @($missing)
    }
}

function Get-DefenderClamAVExecutableVersion {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ScannerPath)

    try {
        $probe = Invoke-DefenderCommand -ExecutablePath $ScannerPath -Arguments @('--version') -Operation 'ClamAV scanner version probe' -SuppressOutputLog
        if ($probe.ExitCode -ne 0) { return $null }
        $match = [regex]::Match([string]$probe.Output, '(?i)ClamAV\s+(\d+\.\d+\.\d+)')
        if ($match.Success) { return $match.Groups[1].Value }
    }
    catch { }
    return $null
}

function Get-DefenderClamAVScannerPath {
    [CmdletBinding()]
    param()

    $installedPath = $null
    $scannerNames = @('clamscan.exe', 'clamdscan.exe')
    foreach ($scannerName in $scannerNames) {
        $command = Get-Command -Name $scannerName -ErrorAction SilentlyContinue
        if ($command -and $command.Source) { $installedPath = $command.Source; break }
    }
    if (-not $installedPath) {
        $candidateDirectories = @(
            (Join-Path $env:ProgramFiles 'ClamAV'),
            (Join-Path ${env:ProgramFiles(x86)} 'ClamAV'),
            (Join-Path $env:ProgramFiles 'ClamWin'),
            (Join-Path $env:ProgramFiles 'ClamWin\bin'),
            (Join-Path $env:ProgramData 'ClamAV')
        ) | Where-Object { -not [string]::IsNullOrWhiteSpace($_) } | Select-Object -Unique
        foreach ($directory in $candidateDirectories) {
            foreach ($scannerName in $scannerNames) {
                $candidatePath = Join-Path $directory $scannerName
                if (Test-Path -LiteralPath $candidatePath -PathType Leaf) { $installedPath = $candidatePath; break }
            }
            if ($installedPath) { break }
        }
    }
    $bundledDirectory = Get-DefenderBundledClamAVDirectory
    $bundledPath = if ($bundledDirectory) { Join-Path $bundledDirectory 'clamscan.exe' } else { $null }
    if ($bundledPath -and -not (Test-Path -LiteralPath $bundledPath -PathType Leaf)) { $bundledPath = $null }
    if (-not $installedPath) { return $bundledPath }
    if (-not $bundledPath) { return $installedPath }
    $installedVersion = Get-DefenderClamAVExecutableVersion -ScannerPath $installedPath
    $bundledVersion = Get-DefenderClamAVExecutableVersion -ScannerPath $bundledPath
    if ($bundledVersion -and (-not $installedVersion -or [version]$bundledVersion -gt [version]$installedVersion)) {
        return $bundledPath
    }
    return $installedPath
}

function Get-DefenderClamAVDatabasePath {
    [CmdletBinding()]
    param()

    $applicationDataDirectory = Get-DefenderClamAVDataDirectory
    $applicationDatabaseDirectory = $applicationDataDirectory
    return $applicationDatabaseDirectory
}

function Get-DefenderClamAVScanArguments {
    [CmdletBinding()]
    param(
        [string]$DatabasePath,
        [Parameter(Mandatory = $true)][ValidateSet('Full', 'Custom')][string]$ScanLevel,
        [string]$CustomPath
    )

    $arguments = @('-r')
    if (-not [string]::IsNullOrWhiteSpace($DatabasePath)) {
        $arguments += @('--database=' + $DatabasePath)
    }

    if ($ScanLevel -eq 'Custom') {
        $arguments += @($CustomPath)
    }
    else {
        $arguments += @((Join-Path $env:SystemDrive 'Users'))
    }

    return $arguments
}

function ConvertFrom-DefenderClamAVOutput {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][int]$ExitCode,
        [AllowNull()][string]$Output
    )

    $text = if ([string]::IsNullOrWhiteSpace($Output)) { '' } else { $Output }

    $threats = @()
    foreach ($match in [regex]::Matches($text, '(?m)^(.+?):\s+(.+?)\s+FOUND\s*$')) {
        $threats += [pscustomobject][ordered]@{
            Path  = $match.Groups[1].Value.Trim()
            Virus = $match.Groups[2].Value.Trim()
        }
    }

    $knownViruses = [regex]::Match($text, '(?m)^Known viruses:\s*(\d+)').Groups[1].Value
    $engineVersion = [regex]::Match($text, '(?m)^Engine version:\s*([^\r\n]+)').Groups[1].Value.Trim()
    $scannedDirectories = [regex]::Match($text, '(?m)^Scanned directories:\s*(\d+)').Groups[1].Value
    $scannedFiles = [regex]::Match($text, '(?m)^Scanned files:\s*(\d+)').Groups[1].Value
    $infectedFiles = [regex]::Match($text, '(?m)^Infected files:\s*(\d+)').Groups[1].Value

    return [pscustomobject][ordered]@{
        ExitCode           = $ExitCode
        EngineVersion      = $engineVersion
        KnownViruses       = if ([string]::IsNullOrWhiteSpace($knownViruses)) { 0 } else { [int]$knownViruses }
        ScannedDirectories = if ([string]::IsNullOrWhiteSpace($scannedDirectories)) { 0 } else { [int]$scannedDirectories }
        ScannedFiles       = if ([string]::IsNullOrWhiteSpace($scannedFiles)) { 0 } else { [int]$scannedFiles }
        InfectedFiles      = if ([string]::IsNullOrWhiteSpace($infectedFiles)) { 0 } else { [int]$infectedFiles }
        Threats            = $threats
    }
}

function Invoke-DefenderClamAVScan {
    [CmdletBinding()]
    param(
        [string]$CustomPath,
        [string]$ScannerPath,
        [string]$DatabasePath,
        [switch]$SkipDatabaseUpdate
    )

    $scanLevel = if ([string]::IsNullOrWhiteSpace($CustomPath)) { 'Full' } else { 'Custom' }

    if ($scanLevel -eq 'Custom') {
        try {
            $CustomPath = Resolve-DefenderPath -Path $CustomPath -RequireExisting
        }
        catch {
            return New-DefenderResult -Component 'ClamAVScan' -Status 'Failure' -Message $_.Exception.Message -Data $null
        }
    }

    if ([string]::IsNullOrWhiteSpace($ScannerPath)) {
        $ScannerPath = Get-DefenderClamAVScannerPath
    }
    if ([string]::IsNullOrWhiteSpace($ScannerPath)) {
        return New-DefenderResult -Component 'ClamAVScan' -Status 'Failure' -Message 'ClamAV scanner (clamscan.exe / clamdscan.exe) was not found. Install ClamAV or add clamscan to PATH, then retry.' -Data $null
    }

    $databasePathWasSpecified = -not [string]::IsNullOrWhiteSpace($DatabasePath)
    if (-not $databasePathWasSpecified) {
        $DatabasePath = Get-DefenderClamAVDatabasePath
    }

    if (-not (Test-DefenderClamAVDatabaseReady -DatabasePath $DatabasePath)) {
        if ($databasePathWasSpecified) {
            return New-DefenderResult -Component 'ClamAVScan' -Status 'Failure' -Message ('指定的 ClamAV 病毒库目录无有效数据库：{0}' -f $DatabasePath) -Data $null
        }
        if ($SkipDatabaseUpdate) {
            return New-DefenderResult -Component 'ClamAVScan' -Status 'Failure' -Message 'ClamAV 病毒库未就绪；联合查杀已经执行过一次数据库更新，本阶段不重复请求 CDN。' -Data $null
        }
        Write-DefenderLog -Component 'ClamAVScan' -Message '病毒库不存在，首次扫描前开始下载官方签名库。'
        $databaseUpdate = Invoke-DefenderClamAVDatabaseUpdate
        if (-not (Test-DefenderClamAVDatabaseReady -DatabasePath $DatabasePath)) {
            return New-DefenderResult -Component 'ClamAVScan' -Status 'Failure' -Message ('ClamAV 病毒库尚未准备好，扫描已停止：{0}' -f $databaseUpdate.Message) -Data $databaseUpdate.Data
        }
    }

    $arguments = Get-DefenderClamAVScanArguments -DatabasePath $DatabasePath -ScanLevel $scanLevel -CustomPath $CustomPath
    Write-DefenderLog -Component 'ClamAVScan' -Message ('扫描开始：target={0} database={1}' -f $(if ($scanLevel -eq 'Custom') { $CustomPath } else { Join-Path $env:SystemDrive 'Users'}), (Get-DefenderRedactedPath -Path $DatabasePath))
    $execution = Invoke-DefenderCommand -ExecutablePath $ScannerPath -Arguments $arguments -Operation ('ClamAV {0} scan' -f $scanLevel)
    $summary = ConvertFrom-DefenderClamAVOutput -ExitCode $execution.ExitCode -Output $execution.Output

    $status = 'Success'
    $message = 'ClamAV scan completed; no threats found.'
    if ($execution.ExitCode -eq 1) {
        $status = 'Partial'
        $message = "ClamAV scan found $($summary.InfectedFiles) infected file(s)."
    }
    elseif ($execution.ExitCode -ne 0) {
        if ($summary.ScannedFiles -eq 0 -and $summary.InfectedFiles -eq 0) {
            $status = 'Failure'
            $message = 'ClamAV scan failed before scanning any files; check the ClamAV installation and database path.'
        }
        else {
            $status = 'Partial'
            $message = "ClamAV scan finished with errors (exit code $($execution.ExitCode)); scanned $($summary.ScannedFiles) file(s), infected $($summary.InfectedFiles)."
        }
    }

    $reportedThreats = @($summary.Threats | Select-Object -First 500)

    return New-DefenderResult -Component 'ClamAVScan' -Status $status -Message $message -Data ([pscustomobject][ordered]@{
        ScanLevel      = $scanLevel
        Target         = if ($scanLevel -eq 'Custom') { $CustomPath } else { (Join-Path $env:SystemDrive 'Users') }
        ScannerPath    = Get-DefenderRedactedPath -Path $ScannerPath
        DatabasePath   = Get-DefenderRedactedPath -Path $DatabasePath
        EngineVersion  = $summary.EngineVersion
        KnownViruses   = $summary.KnownViruses
        ScannedFiles   = $summary.ScannedFiles
        InfectedFiles  = $summary.InfectedFiles
        Threats        = $reportedThreats
    })
}

function Get-DefenderClamAVFreshclamPath {
    [CmdletBinding()]
    param()

    $bundledDirectory = Get-DefenderBundledClamAVDirectory
    if (-not [string]::IsNullOrWhiteSpace($bundledDirectory)) {
        $bundledUpdater = Join-Path $bundledDirectory 'freshclam.exe'
        if (Test-Path -LiteralPath $bundledUpdater -PathType Leaf) {
            return $bundledUpdater
        }
    }

    $command = Get-Command -Name 'freshclam.exe' -ErrorAction SilentlyContinue
    if ($null -ne $command) {
        return $command.Source
    }

    $candidateDirectories = @(
        (Join-Path $env:ProgramFiles 'ClamAV'),
        (Join-Path ${env:ProgramFiles(x86)} 'ClamAV')
    ) | Where-Object { -not [string]::IsNullOrWhiteSpace($_) } | Select-Object -Unique

    foreach ($directory in $candidateDirectories) {
        $candidatePath = Join-Path $directory 'freshclam.exe'
        if (Test-Path -LiteralPath $candidatePath -PathType Leaf) {
            return $candidatePath
        }
    }

    return $null
}

function Get-DefenderClamAVConfigPath {
    [CmdletBinding()]
    param()

    $applicationDataDirectory = Get-DefenderClamAVDataDirectory
    if (-not [string]::IsNullOrWhiteSpace($applicationDataDirectory)) {
        $configPath = Join-Path $applicationDataDirectory 'FreshClam.conf'
        $databasePath = $applicationDataDirectory
        $configuration = "DatabaseDirectory `"$databasePath`"`r`nDatabaseMirror database.clamav.net`r`n"
        if (-not (Test-Path -LiteralPath $configPath -PathType Leaf) -or (Get-Content -LiteralPath $configPath -Raw -ErrorAction SilentlyContinue) -ne $configuration) {
            [System.IO.File]::WriteAllText($configPath, $configuration, [System.Text.Encoding]::ASCII)
            Write-DefenderLog -Component 'ClamAVUpdate' -Message ('已生成 FreshClam 配置：{0}' -f $configPath)
        }
        return $configPath
    }

    return $null
}

function Invoke-DefenderClamAVDatabaseUpdate {
    [CmdletBinding()]
    param(
        [string]$FreshclamPath,
        [string]$ConfigPath
    )

    if ([string]::IsNullOrWhiteSpace($FreshclamPath)) {
        $FreshclamPath = Get-DefenderClamAVFreshclamPath
    }
    if ([string]::IsNullOrWhiteSpace($FreshclamPath)) {
        return New-DefenderResult -Component 'ClamAVUpdate' -Status 'Failure' -Message 'ClamAV updater (freshclam.exe) was not found. Install ClamAV or add freshclam to PATH, then retry.' -Data $null
    }

    if ([string]::IsNullOrWhiteSpace($ConfigPath)) {
        $ConfigPath = Get-DefenderClamAVConfigPath
    }
    if ([string]::IsNullOrWhiteSpace($ConfigPath)) {
        return New-DefenderResult -Component 'ClamAVUpdate' -Status 'Failure' -Message 'ClamAV 本地数据目录不可用，已停止更新以避免在软件目录外写入病毒库。' -Data $null
    }

    $arguments = @()
    if (-not [string]::IsNullOrWhiteSpace($ConfigPath)) {
        $arguments += @('--config-file=' + $ConfigPath)
    }

    Write-DefenderLog -Component 'ClamAVUpdate' -Message '开始连接 ClamAV CDN 检查并更新病毒库。'
    $execution = Invoke-DefenderCommand -ExecutablePath $FreshclamPath -Arguments $arguments -Operation 'ClamAV database update' -NetworkOperation
    $output = $execution.Output

    # freshclam returns 0 both when the database was updated and when it was
    # already current (older builds used to return 1 for the latter — see
    # Cisco-Talos/clamav commit 745bb06). A non-zero code is not always fatal:
    # the ClamAV CDN rate-limits clients and parks them in a cool-down, in which
    # case the existing database is simply left untouched.
    $upToDate = ($output -match '(?i)(database is up.?to.?date|is up.?to.?date)')
    $rateLimited = ($output -match '(?i)(rate limited|blocked by the CDN|cool.?down until)')

    if ($rateLimited) {
        # The CDN parks a host in a cool-down after answering 429/403; nothing is
        # downloaded, so report it as skipped rather than as a successful update.
        $status = 'Partial'
        $message = 'ClamAV signature update skipped: the ClamAV CDN is rate-limiting this host (cool-down). The existing database is unchanged; retry once the cool-down expires.'
    }
    elseif ($execution.ExitCode -eq 0 -or ($execution.ExitCode -eq 1 -and $upToDate)) {
        $status = 'Success'
        $message = if ($upToDate) { 'ClamAV virus database is already up to date.' } else { 'ClamAV virus database updated successfully.' }
    }
    else {
        $status = 'Failure'
        $message = "ClamAV virus database update failed (freshclam exit code $($execution.ExitCode))."
    }

    if ($output -and $output.Length -gt 2000) {
        $output = $output.Substring(0, 2000)
    }

    return New-DefenderResult -Component 'ClamAVUpdate' -Status $status -Message $message -Data ([pscustomobject][ordered]@{
        FreshclamPath = Get-DefenderRedactedPath -Path $FreshclamPath
        ConfigPath    = Get-DefenderRedactedPath -Path $ConfigPath
        UpdateCode    = $execution.ExitCode
        Output        = $output
    })
}

Set-StrictMode -Version Latest

$script:YaraXToolRoot = $null

function Set-DefenderYaraXToolRoot {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ToolRoot)

    $script:YaraXToolRoot = $ToolRoot
}

function Get-DefenderYaraXRuntimeRoot {
    [CmdletBinding()]
    param()

    if ([string]::IsNullOrWhiteSpace($script:YaraXToolRoot)) { return $null }
    return (Join-Path $script:YaraXToolRoot 'runtimes\yaraX')
}

function Get-DefenderYaraXScannerPath {
    [CmdletBinding()]
    param([switch]$BundledOnly)

    $installedPath = $null
    if (-not $BundledOnly) {
        $installed = Get-Command -Name 'yr.exe' -ErrorAction SilentlyContinue
        if ($installed -and $installed.Source) { $installedPath = $installed.Source }
        if (-not $installedPath) {
            foreach ($programRoot in @($env:ProgramW6432, $env:ProgramFiles, [Environment]::GetEnvironmentVariable('ProgramFiles(x86)'))) {
                if (-not $programRoot) { continue }
                foreach ($name in @('YARA-X', 'YaraX')) {
                    $candidate = Join-Path (Join-Path $programRoot $name) 'yr.exe'
                    if (Test-Path -LiteralPath $candidate -PathType Leaf) { $installedPath = $candidate; break }
                }
                if ($installedPath) { break }
            }
        }
    }
    $runtimeRoot = Get-DefenderYaraXRuntimeRoot
    $bundledPath = $null
    if ($runtimeRoot) {
        $directScanner = Join-Path $runtimeRoot 'yr.exe'
        if (Test-Path -LiteralPath $directScanner -PathType Leaf) {
            $bundledPath = $directScanner
        }
        else {
            $activeVersionPath = Join-Path $runtimeRoot 'ActiveVersion.txt'
            if (Test-Path -LiteralPath $activeVersionPath -PathType Leaf) {
                $activeVersion = (Get-Content -LiteralPath $activeVersionPath -Raw -ErrorAction SilentlyContinue).Trim()
                if ($activeVersion -match '^\d+\.\d+\.\d+$') {
                    $versionDirectory = Join-Path (Join-Path $runtimeRoot 'versions') $activeVersion
                    $scanner = Get-ChildItem -LiteralPath $versionDirectory -Filter 'yr.exe' -File -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1
                    if ($scanner) { $bundledPath = $scanner.FullName }
                }
            }
        }
    }
    if ($BundledOnly -or -not $installedPath) { return $bundledPath }
    if (-not $bundledPath) { return $installedPath }
    $installedVersion = Get-DefenderYaraXScannerVersion -ScannerPath $installedPath
    $bundledVersion = Get-DefenderYaraXScannerVersion -ScannerPath $bundledPath
    if ($bundledVersion -and (-not $installedVersion -or [version]$bundledVersion -gt [version]$installedVersion)) {
        return $bundledPath
    }
    return $installedPath
}

function Get-DefenderYaraXScannerVersion {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ScannerPath)

    try {
        $probe = Invoke-DefenderCommand -ExecutablePath $ScannerPath -Arguments @('--version') -Operation 'YARA-X scanner version probe' -SuppressOutputLog
        if ($probe.ExitCode -ne 0) { return $null }
        $match = [regex]::Match([string]$probe.Output, '\d+\.\d+\.\d+')
        if ($match.Success) { return $match.Value }
    }
    catch { }
    return $null
}

function Get-DefenderYaraXLatestRelease {
    [CmdletBinding()]
    param()

    $uri = 'https://api.github.com/repos/VirusTotal/yara-x/releases/latest'
    Write-DefenderLog -Component 'YaraXRuntimeUpdate' -Message ('查询 YARA-X 官方 Windows x64 发布：{0}' -f $uri)
    $release = Invoke-RestMethod -Uri $uri -Headers @{ 'User-Agent' = 'AntiDefender' } -TimeoutSec 30 -ErrorAction Stop
    $tagVersion = [regex]::Match([string]$release.tag_name, '^v?(\d+\.\d+\.\d+)$')
    if (-not $tagVersion.Success) { throw 'YARA-X official release tag has an unsupported version format.' }
    $version = $tagVersion.Groups[1].Value
    $assetName = 'yara-x-v{0}-x86_64-pc-windows-msvc.zip' -f $version
    $asset = @($release.assets | Where-Object { $_.name -eq $assetName } | Select-Object -First 1)[0]
    if ($null -eq $asset) { throw "Official YARA-X $version release does not contain the Windows x64 CLI package." }
    if ([string]$asset.digest -notmatch '^sha256:([0-9a-fA-F]{64})$') { throw "Official YARA-X $version release has no SHA-256 digest for $assetName." }
    return [pscustomobject][ordered]@{
        Version = $version
        AssetName = $assetName
        AssetUri = [string]$asset.browser_download_url
        Sha256 = $Matches[1].ToLowerInvariant()
        ReleaseUrl = [string]$release.html_url
    }
}

function Copy-DefenderYaraXArchiveEntry {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][object]$Entry,
        [Parameter(Mandatory = $true)][string]$Destination
    )

    $destinationDirectory = Split-Path -Parent $Destination
    [IO.Directory]::CreateDirectory($destinationDirectory) | Out-Null
    $inputStream = $Entry.Open()
    try {
        $outputStream = [IO.File]::Open($Destination, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
        try { $inputStream.CopyTo($outputStream) } finally { $outputStream.Dispose() }
    }
    finally { $inputStream.Dispose() }
}

function Install-DefenderYaraXRelease {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][object]$Release,
        [Parameter(Mandatory = $true)][string]$RuntimeRoot
    )

    $downloads = Join-Path $script:YaraXToolRoot 'downloads'
    [IO.Directory]::CreateDirectory($downloads) | Out-Null
    $archivePath = Join-Path $downloads ('YaraX{0}WinX64.zip' -f ($Release.Version -replace '\.', ''))
    $licensePath = Join-Path $downloads ('YaraX{0}LICENSE.txt' -f ($Release.Version -replace '\.', ''))
    if ((Test-Path -LiteralPath $archivePath -PathType Leaf) -and (Get-FileHash -LiteralPath $archivePath -Algorithm SHA256).Hash.ToLowerInvariant() -ne $Release.Sha256) {
        Remove-Item -LiteralPath $archivePath -Force -ErrorAction Stop
    }
    if (-not (Test-Path -LiteralPath $archivePath -PathType Leaf)) {
        Write-DefenderLog -Component 'YaraXRuntimeUpdate' -Message ('下载官方 YARA-X 二进制包：version={0} uri={1}' -f $Release.Version, $Release.AssetUri)
        Invoke-WebRequest -Uri $Release.AssetUri -OutFile $archivePath -UseBasicParsing -TimeoutSec 300 -ErrorAction Stop
    }
    $actualHash = (Get-FileHash -LiteralPath $archivePath -Algorithm SHA256 -ErrorAction Stop).Hash.ToLowerInvariant()
    if ($actualHash -ne $Release.Sha256) { throw "YARA-X binary SHA-256 mismatch: expected=$($Release.Sha256) actual=$actualHash" }
    $licenseUri = 'https://raw.githubusercontent.com/VirusTotal/yara-x/v{0}/LICENSE' -f $Release.Version
    if (-not (Test-Path -LiteralPath $licensePath -PathType Leaf)) { Invoke-WebRequest -Uri $licenseUri -OutFile $licensePath -UseBasicParsing -TimeoutSec 30 -ErrorAction Stop }
    $licenseText = Get-Content -LiteralPath $licensePath -Raw -ErrorAction Stop
    if ($licenseText -notmatch 'Redistribution and use in source and binary forms') { throw "YARA-X official license file is missing or invalid: $licenseUri" }

    $destination = $RuntimeRoot

    $staging = Join-Path $downloads ('YaraXStaging{0}{1}' -f ($Release.Version -replace '\.', ''), ([guid]::NewGuid().ToString('N')))
    [IO.Directory]::CreateDirectory($staging) | Out-Null
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::OpenRead($archivePath)
    try {
        foreach ($entry in $archive.Entries) {
            if ([string]::IsNullOrWhiteSpace($entry.FullName) -or $entry.FullName.EndsWith('/')) { continue }
            $relative = $entry.FullName -replace '/', '\'
            $target = Join-Path $staging $relative
            $fullTarget = [IO.Path]::GetFullPath($target)
            $fullStaging = [IO.Path]::GetFullPath($staging).TrimEnd('\') + '\'
            if (-not $fullTarget.StartsWith($fullStaging, [StringComparison]::OrdinalIgnoreCase)) { throw "YARA-X archive entry escaped staging root: $($entry.FullName)" }
            Copy-DefenderYaraXArchiveEntry -Entry $entry -Destination $target
        }
    }
    finally { $archive.Dispose() }

    $stagedScanner = Get-ChildItem -LiteralPath $staging -Filter 'yr.exe' -File -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($null -eq $stagedScanner) { throw 'Verified YARA-X Windows package did not contain yr.exe.' }
    Copy-Item -LiteralPath $licensePath -Destination (Join-Path $staging 'LICENSE') -Force
    $versionCheck = Invoke-DefenderCommand -ExecutablePath $stagedScanner.FullName -Arguments @('--version') -Operation ('YARA-X staged runtime validation {0}' -f $Release.Version)
    if ($versionCheck.ExitCode -ne 0 -or $versionCheck.Output -notmatch [regex]::Escape($Release.Version)) { throw "Downloaded YARA-X package did not report expected version $($Release.Version)." }
    @(
        'YARA-X official Windows x64 CLI runtime',
        ('Version: {0}' -f $Release.Version),
        ('Binary source: {0}' -f $Release.AssetUri),
        ('Binary SHA-256: {0}' -f $Release.Sha256),
        'Project: https://github.com/VirusTotal/yara-x',
        ('License: BSD 3-Clause; license source: {0}' -f $licenseUri)
    ) | Set-Content -LiteralPath (Join-Path $staging 'AntiDefenderThirdPartyNotices.txt') -Encoding UTF8
    Set-Content -LiteralPath (Join-Path $staging 'ActiveVersion.txt') -Value $Release.Version -Encoding ASCII
    $layoutModule = Join-Path $script:YaraXToolRoot 'scripts\modules\RuntimeLayout.psm1'
    Import-Module -Name $layoutModule -Force -ErrorAction Stop
    Publish-AntiDefenderVerifiedRuntime -ToolRoot $script:YaraXToolRoot -Module 'yaraX' -StagePath $staging | Out-Null
    return $destination
}

function Clear-DefenderYaraXOldDownloadCache {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][object]$Release)

    $cacheModulePath = Join-Path $script:YaraXToolRoot 'scripts\modules\DownloadCache.psm1'
    Import-Module -Name $cacheModulePath -Force -ErrorAction Stop
    $versionToken = $Release.Version -replace '\.', ''
    $keepPaths = @(
        (Join-Path $script:YaraXToolRoot ('downloads\YaraX{0}WinX64.zip' -f $versionToken)),
        (Join-Path $script:YaraXToolRoot ('downloads\YaraX{0}LICENSE.txt' -f $versionToken))
    )
    $result = Clear-AntiDefenderOldDownloadCache -ToolRoot $script:YaraXToolRoot -Component 'YARA-X' -FilePatterns @('YaraX*WinX64.zip', 'YaraX*LICENSE.txt') -KeepPaths $keepPaths
    Write-DefenderLog -Component 'YaraXRuntimeUpdate' -Message ('YARA-X 下载归档已保留：count={0}' -f $result.Skipped)
    return $result
}

function Invoke-DefenderYaraXRuntimeUpdate {
    [CmdletBinding()]
    param()

    $runtimeRoot = Get-DefenderYaraXRuntimeRoot
    if ([string]::IsNullOrWhiteSpace($runtimeRoot)) {
        return New-DefenderResult -Component 'YaraXRuntimeUpdate' -Status 'Failure' -Message '未设置软件目录，无法检查 YARA-X 官方运行时。' -Data $null
    }
    $currentScanner = Get-DefenderYaraXScannerPath -BundledOnly
    $currentVersion = $null
    if (-not [string]::IsNullOrWhiteSpace($currentScanner)) {
        $currentVersion = (Get-Content -LiteralPath (Join-Path $runtimeRoot 'ActiveVersion.txt') -Raw -ErrorAction SilentlyContinue).Trim()
    }
    try {
        $release = Get-DefenderYaraXLatestRelease
        if ($currentScanner -and $currentVersion -eq $release.Version) {
            $currentLicense = Join-Path $runtimeRoot 'LICENSE'
            $runtimeVersionCheck = Invoke-DefenderCommand -ExecutablePath $currentScanner -Arguments @('--version') -Operation 'YARA-X active runtime validation'
            if ($runtimeVersionCheck.ExitCode -eq 0 -and $runtimeVersionCheck.Output -match [regex]::Escape($release.Version) -and
                (Test-Path -LiteralPath $currentLicense -PathType Leaf)) {
                Clear-DefenderYaraXOldDownloadCache -Release $release | Out-Null
                return New-DefenderResult -Component 'YaraXRuntimeUpdate' -Status 'Success' -Message ('YARA-X 官方运行时已是最新版本：{0}。' -f $currentVersion) -Data ([pscustomobject][ordered]@{ CurrentVersion = $currentVersion; LatestVersion = $release.Version; ScannerPath = Get-DefenderRedactedPath -Path $currentScanner; ReleaseUrl = $release.ReleaseUrl })
            }
            Write-DefenderLog -Level WARN -Component 'YaraXRuntimeUpdate' -Message '本地 YARA-X 运行包不完整，重新下载并安装同版本。'
        }
        $installedDirectory = Install-DefenderYaraXRelease -Release $release -RuntimeRoot $runtimeRoot
        Clear-DefenderYaraXOldDownloadCache -Release $release | Out-Null
        return New-DefenderResult -Component 'YaraXRuntimeUpdate' -Status 'Success' -Message ('YARA-X 官方运行时已更新至 {0}。' -f $release.Version) -Data ([pscustomobject][ordered]@{ PreviousVersion = $currentVersion; CurrentVersion = $release.Version; RuntimePath = Get-DefenderRedactedPath -Path $installedDirectory; ReleaseUrl = $release.ReleaseUrl })
    }
    catch {
        if ($currentScanner) {
            Write-DefenderLog -Level WARN -Component 'YaraXRuntimeUpdate' -Message ('运行时更新失败，继续使用有效的现有版本：version={0} reason={1}' -f $currentVersion, $_.Exception.Message)
            return New-DefenderResult -Component 'YaraXRuntimeUpdate' -Status 'Partial' -Message ('YARA-X 更新失败，继续使用现有版本 {0}：{1}' -f $currentVersion, $_.Exception.Message) -Data ([pscustomobject][ordered]@{ CurrentVersion = $currentVersion; ScannerPath = Get-DefenderRedactedPath -Path $currentScanner })
        }
        return New-DefenderResult -Component 'YaraXRuntimeUpdate' -Status 'Failure' -Message ('YARA-X 官方运行时更新失败：{0}' -f $_.Exception.Message) -Data ([pscustomobject][ordered]@{ RuntimeRoot = $runtimeRoot })
    }
}

function Get-DefenderYaraXLatestRulesCommit {
    [CmdletBinding()]
    param()

    $uri = 'https://api.github.com/repos/reversinglabs/reversinglabs-yara-rules/commits/develop'
    Write-DefenderLog -Component 'YaraXRulesUpdate' -Message ('查询 ReversingLabs YARA 规则提交：{0}' -f $uri)
    $commit = Invoke-RestMethod -Uri $uri -Headers @{ 'User-Agent' = 'AntiDefender' } -TimeoutSec 30 -ErrorAction Stop
    $sha = [string]$commit.sha
    if ($sha -notmatch '^[0-9a-fA-F]{40}$') { throw 'ReversingLabs YARA rules API returned an invalid Git commit SHA.' }
    return [pscustomobject][ordered]@{ Sha = $sha.ToLowerInvariant(); ArchiveUri = ('https://codeload.github.com/reversinglabs/reversinglabs-yara-rules/zip/{0}' -f $sha) }
}

function Set-DefenderYaraXActiveRulesVersion {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$DatabaseRoot,
        [Parameter(Mandatory = $true)][string]$Version
    )

    $activePath = Join-Path $DatabaseRoot 'ActiveVersion.txt'
    $temporaryPath = $activePath + '.' + [guid]::NewGuid().ToString('N') + '.tmp'
    $backupPath = $activePath + '.' + [guid]::NewGuid().ToString('N') + '.bak'
    try {
        Set-Content -LiteralPath $temporaryPath -Value $Version -Encoding ASCII
        if (Test-Path -LiteralPath $activePath -PathType Leaf) { [IO.File]::Replace($temporaryPath, $activePath, $backupPath, $true) }
        else { [IO.File]::Move($temporaryPath, $activePath) }
    }
    finally {
        foreach ($path in @($temporaryPath, $backupPath)) {
            if (Test-Path -LiteralPath $path -PathType Leaf) { Remove-Item -LiteralPath $path -Force -ErrorAction SilentlyContinue }
        }
    }
}

function Get-DefenderYaraXActiveRulesDirectory {
    [CmdletBinding()]
    param()

    if ([string]::IsNullOrWhiteSpace($script:YaraXToolRoot)) { return $null }
    $databaseRoot = Join-Path $script:YaraXToolRoot 'databases\yaraX'
    $activePath = Join-Path $databaseRoot 'ActiveVersion.txt'
    if (-not (Test-Path -LiteralPath $activePath -PathType Leaf)) { return $null }
    $activeVersion = (Get-Content -LiteralPath $activePath -Raw -ErrorAction SilentlyContinue).Trim()
    if ($activeVersion -notmatch '^[0-9a-fA-F]{40}-\d+\.\d+\.\d+$') { return $null }
    $activeDirectory = Join-Path (Join-Path $databaseRoot 'versions') $activeVersion
    if (-not (Test-Path -LiteralPath (Join-Path $activeDirectory 'yara-rules.yarc') -PathType Leaf)) { return $null }
    return $activeDirectory
}

function Test-DefenderYaraXRuleDirectoryComplete {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$Directory,
        [Parameter(Mandatory = $true)][string]$Commit,
        [Parameter(Mandatory = $true)][string]$EngineVersion
    )

    $compiledPath = Join-Path $Directory 'yara-rules.yarc'
    $manifestPath = Join-Path $Directory 'RuleDatabaseManifest.json'
    $licensePath = Join-Path $Directory 'LICENSE'
    if (-not (Test-Path -LiteralPath $compiledPath -PathType Leaf) -or -not (Test-Path -LiteralPath $manifestPath -PathType Leaf) -or -not (Test-Path -LiteralPath $licensePath -PathType Leaf)) { return $false }
    try {
        $manifest = Get-Content -LiteralPath $manifestPath -Raw -ErrorAction Stop | ConvertFrom-Json -ErrorAction Stop
        if ([string]$manifest.Commit -ne $Commit -or [string]$manifest.YaraXVersion -ne $EngineVersion -or [int]$manifest.RuleCount -le 0 -or
            [string]$manifest.License -ne 'MIT' -or [string]$manifest.LicensePath -ne 'LICENSE') { return $false }
        if ([string]$manifest.ArchiveSha256 -notmatch '^[0-9a-fA-F]{64}$' -or [string]$manifest.CompiledRulesSha256 -notmatch '^[0-9a-fA-F]{64}$') { return $false }
        $actualCompiledHash = (Get-FileHash -LiteralPath $compiledPath -Algorithm SHA256 -ErrorAction Stop).Hash
        if ($actualCompiledHash -ine [string]$manifest.CompiledRulesSha256) { return $false }
        $licenseText = Get-Content -LiteralPath $licensePath -Raw -ErrorAction Stop
        if ($licenseText -notmatch 'Permission is hereby granted, free of charge' -or
            $licenseText -notmatch 'The above copyright notice and this permission notice' -or
            $licenseText -notmatch 'THE SOFTWARE IS PROVIDED "AS IS"') { return $false }
        return $true
    }
    catch { return $false }
}

function Get-DefenderYaraXLocalScanStatus {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [switch]$BundledOnly
    )

    Set-DefenderYaraXToolRoot -ToolRoot $ToolRoot
    $scannerPath = Get-DefenderYaraXScannerPath -BundledOnly:$BundledOnly
    $rulesDirectory = Get-DefenderYaraXActiveRulesDirectory
    $runtimeRoot = Get-DefenderYaraXRuntimeRoot
    $activeVersionPath = if ($runtimeRoot) { Join-Path $runtimeRoot 'ActiveVersion.txt' } else { $null }
    $engineVersion = if ($activeVersionPath -and (Test-Path -LiteralPath $activeVersionPath -PathType Leaf)) {
        (Get-Content -LiteralPath $activeVersionPath -Raw -ErrorAction SilentlyContinue).Trim()
    }
    else { '' }
    if ($scannerPath) {
        $detectedVersion = Get-DefenderYaraXScannerVersion -ScannerPath $scannerPath
        if ($detectedVersion) { $engineVersion = $detectedVersion }
    }
    $missing = [System.Collections.Generic.List[string]]::new()

    if ([string]::IsNullOrWhiteSpace($scannerPath) -or -not (Test-Path -LiteralPath $scannerPath -PathType Leaf)) {
        $missing.Add('YARA-X 扫描器')
    }
    $rulesReady = $false
    if ($rulesDirectory -and (Split-Path -Leaf $rulesDirectory) -match '^(?<commit>[0-9a-fA-F]{40})-(?<version>\d+\.\d+\.\d+)$') {
        $commit = $Matches.commit
        $rulesVersion = $Matches.version
        if ($engineVersion -eq $rulesVersion) {
            $rulesReady = Test-DefenderYaraXRuleDirectoryComplete -Directory $rulesDirectory -Commit $commit -EngineVersion $engineVersion
        }
    }
    if (-not $rulesReady) { $missing.Add('YARA-X 活动规则库') }

    return [pscustomobject][ordered]@{
        IsReady = ($missing.Count -eq 0)
        ScannerPath = $scannerPath
        RulesDirectory = $rulesDirectory
        EngineVersion = $engineVersion
        RulesReady = $rulesReady
        MissingRequirements = @($missing)
    }
}

function Clear-DefenderYaraXOldRulesDownloadCache {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Commit)

    $cacheModulePath = Join-Path $script:YaraXToolRoot 'scripts\modules\DownloadCache.psm1'
    Import-Module -Name $cacheModulePath -Force -ErrorAction Stop
    $keepPath = Join-Path $script:YaraXToolRoot ('downloads\ReversingLabsYaraRules-{0}.zip' -f $Commit)
    $result = Clear-AntiDefenderOldDownloadCache -ToolRoot $script:YaraXToolRoot -Component 'YARA rules' -FilePatterns @('ReversingLabsYaraRules-*.zip') -KeepPaths @($keepPath)
    Write-DefenderLog -Component 'YaraXRulesUpdate' -Message ('YARA 规则下载归档已保留：count={0}' -f $result.Skipped)
    return $result
}

function Invoke-DefenderYaraXRulesUpdate {
    [CmdletBinding()]
    param([switch]$BundledOnly)

    if ([string]::IsNullOrWhiteSpace($script:YaraXToolRoot)) {
        return New-DefenderResult -Component 'YaraXRulesUpdate' -Status 'Failure' -Message '未设置软件目录，无法更新 YARA 规则库。' -Data $null
    }
    $databaseRoot = Join-Path $script:YaraXToolRoot 'databases\yaraX'
    $currentDirectory = Get-DefenderYaraXActiveRulesDirectory
    $currentVersion = $null
    if ($currentDirectory) { $currentVersion = Split-Path -Leaf $currentDirectory }
    try {
        $latest = Get-DefenderYaraXLatestRulesCommit
        $scannerPath = Get-DefenderYaraXScannerPath -BundledOnly:$BundledOnly
        if ([string]::IsNullOrWhiteSpace($scannerPath)) { throw 'YARA-X runtime is unavailable; cannot validate and compile the downloaded rules.' }
        $engineVersion = Get-DefenderYaraXScannerVersion -ScannerPath $scannerPath
        if (-not $engineVersion) { throw 'YARA-X scanner did not report a usable version.' }
        $currentManifest = $null
        if ($currentDirectory -and (Test-Path -LiteralPath (Join-Path $currentDirectory 'RuleDatabaseManifest.json') -PathType Leaf)) {
            $currentManifest = Get-Content -LiteralPath (Join-Path $currentDirectory 'RuleDatabaseManifest.json') -Raw | ConvertFrom-Json -ErrorAction Stop
        }
        if ($currentManifest -and [string]$currentManifest.Commit -eq $latest.Sha -and [string]$currentManifest.YaraXVersion -eq $engineVersion -and
            (Test-DefenderYaraXRuleDirectoryComplete -Directory $currentDirectory -Commit $latest.Sha -EngineVersion $engineVersion)) {
            Clear-DefenderYaraXOldRulesDownloadCache -Commit $latest.Sha | Out-Null
            return New-DefenderResult -Component 'YaraXRulesUpdate' -Status 'Success' -Message ('YARA 规则库已是最新提交：{0}。' -f $latest.Sha) -Data ([pscustomobject][ordered]@{ CurrentCommit = $latest.Sha; YaraXVersion = $engineVersion; RuleCount = $currentManifest.RuleCount })
        }

        $downloads = Join-Path $script:YaraXToolRoot 'downloads'
        $versions = Join-Path $databaseRoot 'versions'
        [IO.Directory]::CreateDirectory($downloads) | Out-Null
        [IO.Directory]::CreateDirectory($versions) | Out-Null
        $archivePath = Join-Path $downloads ('ReversingLabsYaraRules-{0}.zip' -f $latest.Sha)
        if (-not (Test-Path -LiteralPath $archivePath -PathType Leaf)) {
            Write-DefenderLog -Component 'YaraXRulesUpdate' -Message ('下载 ReversingLabs 官方规则源码快照：commit={0}' -f $latest.Sha)
            Invoke-WebRequest -Uri $latest.ArchiveUri -OutFile $archivePath -UseBasicParsing -TimeoutSec 300 -ErrorAction Stop
        }
        $archiveHash = (Get-FileHash -LiteralPath $archivePath -Algorithm SHA256 -ErrorAction Stop).Hash.ToLowerInvariant()
        $destinationVersion = '{0}-{1}' -f $latest.Sha, $engineVersion
        $destination = Join-Path $versions $destinationVersion
        if (Test-Path -LiteralPath $destination -PathType Container) {
            $existingManifestPath = Join-Path $destination 'RuleDatabaseManifest.json'
            if ((Test-Path -LiteralPath (Join-Path $destination 'yara-rules.yarc') -PathType Leaf) -and (Test-Path -LiteralPath $existingManifestPath -PathType Leaf)) {
                $existingManifest = Get-Content -LiteralPath $existingManifestPath -Raw | ConvertFrom-Json -ErrorAction Stop
                if ([string]$existingManifest.Commit -eq $latest.Sha -and [string]$existingManifest.YaraXVersion -eq $engineVersion -and
                    (Test-DefenderYaraXRuleDirectoryComplete -Directory $destination -Commit $latest.Sha -EngineVersion $engineVersion)) {
                    Set-DefenderYaraXActiveRulesVersion -DatabaseRoot $databaseRoot -Version $destinationVersion
                    Clear-DefenderYaraXOldRulesDownloadCache -Commit $latest.Sha | Out-Null
                    return New-DefenderResult -Component 'YaraXRulesUpdate' -Status 'Success' -Message ('YARA 规则库已切换至有效缓存提交：{0}。' -f $latest.Sha) -Data $existingManifest
                }
            }
            throw "YARA rules version directory already exists with invalid contents: $destination"
        }
        $staging = Join-Path $downloads ('YaraRulesStaging{0}{1}' -f $latest.Sha.Substring(0, 12), ([guid]::NewGuid().ToString('N')))
        [IO.Directory]::CreateDirectory($staging) | Out-Null
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $archive = [IO.Compression.ZipFile]::OpenRead($archivePath)
        try {
            foreach ($entry in $archive.Entries) {
                if ([string]::IsNullOrWhiteSpace($entry.FullName) -or $entry.FullName.EndsWith('/')) { continue }
                $separator = $entry.FullName.IndexOf('/')
                if ($separator -lt 0 -or $separator -eq ($entry.FullName.Length - 1)) { continue }
                $relative = $entry.FullName.Substring($separator + 1).Replace('/', '\')
                if ([string]::IsNullOrWhiteSpace($relative)) { continue }
                $target = Join-Path $staging $relative
                $fullTarget = [IO.Path]::GetFullPath($target)
                $fullStaging = [IO.Path]::GetFullPath($staging).TrimEnd('\') + '\'
                if (-not $fullTarget.StartsWith($fullStaging, [StringComparison]::OrdinalIgnoreCase)) { throw "YARA rules archive entry escaped staging root: $($entry.FullName)" }
                Copy-DefenderYaraXArchiveEntry -Entry $entry -Destination $target
            }
        }
        finally { $archive.Dispose() }

        $rulesDirectory = Join-Path $staging 'yara'
        $rules = @(Get-ChildItem -LiteralPath $rulesDirectory -File -Recurse -ErrorAction SilentlyContinue | Where-Object { $_.Extension -in @('.yar', '.yara') })
        if ($rules.Count -eq 0) { throw 'ReversingLabs rules archive contains no YARA rule files.' }
        $licensePath = Join-Path $staging 'LICENSE'
        if (-not (Test-Path -LiteralPath $licensePath -PathType Leaf)) { throw 'ReversingLabs rules archive is missing its MIT license.' }
        $compiledPath = Join-Path $staging 'yara-rules.yarc'
        $compile = Invoke-DefenderCommand -ExecutablePath $scannerPath -Arguments @('compile', '--path-as-namespace', '--relaxed-re-syntax', '--include-dir', $rulesDirectory, '--output', $compiledPath, $rulesDirectory) -Operation ('Compile ReversingLabs YARA rules at commit {0}' -f $latest.Sha) -SuppressOutputLog
        if ($compile.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $compiledPath -PathType Leaf)) {
            throw ('YARA-X failed to compile ReversingLabs rules at {0}: {1}' -f $latest.Sha, $compile.Output)
        }
        $manifest = [pscustomobject][ordered]@{
            Engine = 'YARA-X'
            YaraXVersion = $engineVersion
            RuleSource = 'ReversingLabs/reversinglabs-yara-rules'
            Commit = $latest.Sha
            ArchiveUri = $latest.ArchiveUri
            ArchiveSha256 = $archiveHash
            RuleCount = $rules.Count
            CompiledRulesSha256 = (Get-FileHash -LiteralPath $compiledPath -Algorithm SHA256).Hash.ToLowerInvariant()
            License = 'MIT'
            LicensePath = 'LICENSE'
            UpdatedAt = (Get-Date).ToUniversalTime().ToString('o')
        }
        [IO.File]::WriteAllText((Join-Path $staging 'RuleDatabaseManifest.json'), ($manifest | ConvertTo-Json -Depth 4) + [Environment]::NewLine, (New-Object System.Text.UTF8Encoding($false)))
        if (-not (Test-DefenderYaraXRuleDirectoryComplete -Directory $staging -Commit $latest.Sha -EngineVersion $engineVersion)) {
            throw 'The staged YARA-X rules database failed its manifest, compiled-file, or license integrity check.'
        }
        [IO.Directory]::CreateDirectory($destination) | Out-Null
        foreach ($name in @('yara-rules.yarc', 'RuleDatabaseManifest.json', 'LICENSE')) {
            Copy-Item -LiteralPath (Join-Path $staging $name) -Destination (Join-Path $destination $name) -ErrorAction Stop
            if ((Get-FileHash -LiteralPath (Join-Path $staging $name) -Algorithm SHA256).Hash -ne
                (Get-FileHash -LiteralPath (Join-Path $destination $name) -Algorithm SHA256).Hash) {
                throw "YARA rule file differs after installation: $name"
            }
        }
        if (-not (Test-DefenderYaraXRuleDirectoryComplete -Directory $destination -Commit $latest.Sha -EngineVersion $engineVersion)) {
            throw 'Installed YARA rule database failed verification.'
        }
        Remove-Item -LiteralPath $staging -Recurse -Force -ErrorAction Stop
        Set-DefenderYaraXActiveRulesVersion -DatabaseRoot $databaseRoot -Version $destinationVersion
        Clear-DefenderYaraXOldRulesDownloadCache -Commit $latest.Sha | Out-Null
        return New-DefenderResult -Component 'YaraXRulesUpdate' -Status 'Success' -Message ('ReversingLabs YARA 规则库已更新：{0} 个规则文件。' -f $rules.Count) -Data $manifest
    }
    catch {
        if ($currentDirectory) {
            Write-DefenderLog -Level WARN -Component 'YaraXRulesUpdate' -Message ('规则库更新失败，继续使用上一有效提交：commit={0} reason={1}' -f $currentVersion, $_.Exception.Message)
            return New-DefenderResult -Component 'YaraXRulesUpdate' -Status 'Partial' -Message ('YARA 规则库更新失败，继续使用已有提交 {0}：{1}' -f $currentVersion, $_.Exception.Message) -Data ([pscustomobject][ordered]@{ CurrentCommit = $currentVersion; RuleDirectory = Get-DefenderRedactedPath -Path $currentDirectory })
        }
        return New-DefenderResult -Component 'YaraXRulesUpdate' -Status 'Failure' -Message ('ReversingLabs YARA 规则库更新失败：{0}' -f $_.Exception.Message) -Data ([pscustomobject][ordered]@{ DatabaseRoot = $databaseRoot })
    }
}

function ConvertFrom-DefenderYaraXOutput {
    [CmdletBinding()]
    param([AllowNull()][string]$Output)

    $matches = @()
    foreach ($line in @($Output -split "`r?`n")) {
        if ([string]::IsNullOrWhiteSpace($line)) { continue }
        try { $record = $line | ConvertFrom-Json -ErrorAction Stop } catch { continue }
        $rules = @($record.rules)
        foreach ($rule in $rules) {
            $identifier = [string]$rule.identifier
            if ([string]::IsNullOrWhiteSpace($identifier)) { $identifier = [string]$rule.name }
            $description = $null
            if ($null -ne $rule.meta) {
                if ($rule.meta -is [System.Collections.IDictionary]) { $description = $rule.meta.description }
                else { $description = $rule.meta.description }
            }
            $matches += [pscustomobject][ordered]@{
                Path = [string]$record.path
                Rule = $identifier
                Description = [string]$description
            }
        }
    }
    return $matches
}

function Invoke-DefenderYaraXScan {
    [CmdletBinding()]
    param([string]$CustomPath)

    $scanLevel = if ([string]::IsNullOrWhiteSpace($CustomPath)) { 'Full' } else { 'Custom' }
    if ($scanLevel -eq 'Custom') {
        try { $CustomPath = Resolve-DefenderPath -Path $CustomPath -RequireExisting }
        catch { return New-DefenderResult -Component 'YaraXScan' -Status 'Failure' -Message $_.Exception.Message -Data $null }
    }
    $scannerPath = Get-DefenderYaraXScannerPath
    if ([string]::IsNullOrWhiteSpace($scannerPath)) {
        return New-DefenderResult -Component 'YaraXScan' -Status 'Failure' -Message 'YARA-X Windows CLI runtime is unavailable.' -Data $null
    }
    $rulesDirectory = Get-DefenderYaraXActiveRulesDirectory
    if ([string]::IsNullOrWhiteSpace($rulesDirectory)) {
        return New-DefenderResult -Component 'YaraXScan' -Status 'Failure' -Message 'A compiled ReversingLabs YARA rule database is unavailable.' -Data $null
    }
    $compiledPath = Join-Path $rulesDirectory 'yara-rules.yarc'
    try {
        $engineVersion = (Get-Content -LiteralPath (Join-Path (Get-DefenderYaraXRuntimeRoot) 'ActiveVersion.txt') -Raw -ErrorAction Stop).Trim()
        $databaseManifest = Get-Content -LiteralPath (Join-Path $rulesDirectory 'RuleDatabaseManifest.json') -Raw -ErrorAction Stop | ConvertFrom-Json -ErrorAction Stop
    }
    catch {
        return New-DefenderResult -Component 'YaraXScan' -Status 'Failure' -Message ('无法读取 YARA-X 运行时或规则库元数据：{0}' -f $_.Exception.Message) -Data $null
    }
    if ([string]$databaseManifest.YaraXVersion -ne $engineVersion) {
        return New-DefenderResult -Component 'YaraXScan' -Status 'Failure' -Message ('YARA-X 规则库由版本 {0} 编译，当前引擎版本为 {1}；请先更新引擎和规则库。' -f $databaseManifest.YaraXVersion, $engineVersion) -Data ([pscustomobject][ordered]@{ RuleDatabaseCommit = $databaseManifest.Commit; CompiledWith = $databaseManifest.YaraXVersion; EngineVersion = $engineVersion })
    }
    $target = if ($scanLevel -eq 'Custom') { $CustomPath } else { Join-Path $env:SystemDrive 'Users' }
    $arguments = @('scan', '--compiled-rules', $compiledPath, '--recursive', '--output-format', 'ndjson', '--print-meta', '--disable-console-logs', $target)
    Write-DefenderLog -Component 'YaraXScan' -Message ('YARA-X 扫描开始：level={0} target={1} rulesCommit={2}' -f $scanLevel, $target, (Split-Path -Leaf $rulesDirectory))
    $execution = Invoke-DefenderCommand -ExecutablePath $scannerPath -Arguments $arguments -Operation ('YARA-X {0} scan' -f $scanLevel) -SuppressOutputLog
    $matches = @(ConvertFrom-DefenderYaraXOutput -Output $execution.Output)
    $reportedMatches = @($matches | Select-Object -First 500)
    if ($execution.ExitCode -eq 0 -and $matches.Count -eq 0) {
        $status = 'Success'
        $message = 'YARA-X rule scan completed; no matches found.'
    }
    elseif ($matches.Count -gt 0) {
        $status = 'Partial'
        $message = ('YARA-X rules matched {0} file/rule pair(s); findings are reported only and were not quarantined or removed.' -f $matches.Count)
    }
    else {
        $status = 'Failure'
        $message = ('YARA-X scan failed with exit code {0}.' -f $execution.ExitCode)
    }
    return New-DefenderResult -Component 'YaraXScan' -Status $status -Message $message -Data ([pscustomobject][ordered]@{
        ScanLevel = $scanLevel
        Target = $target
        EngineVersion = $engineVersion
        RuleDatabaseCommit = $databaseManifest.Commit
        RuleMatches = $matches.Count
        ReportedMatches = $reportedMatches
        OutputTruncated = ($matches.Count -gt $reportedMatches.Count)
    })
}

Set-StrictMode -Version Latest

function Get-DefenderCombinedScanDecision {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)]
        [ValidateSet('UpdateThenScan', 'LocalScan')]
        [string]$UpdatePolicy,

        [Parameter(Mandatory = $true)]
        [bool]$LocalScanReady,

        [AllowEmptyCollection()]
        [object[]]$UpdateResults = @()
    )

    if (-not $LocalScanReady) {
        return [pscustomobject][ordered]@{
            Decision = 'Failure'
            Status = 'Failure'
            Message = 'ClamAV 本地扫描器或病毒库不可用，无法继续联合查杀。'
            FailedUpdates = @($UpdateResults | Where-Object { $_.Status -in @('Partial', 'Failure') })
        }
    }

    if ($UpdatePolicy -eq 'LocalScan') {
        return [pscustomobject][ordered]@{
            Decision = 'LocalScan'
            Status = 'Success'
            Message = '按用户选择跳过在线更新，使用本地引擎和病毒库查杀。'
            FailedUpdates = @()
        }
    }

    $failedUpdates = @($UpdateResults | Where-Object { $_.Status -in @('Partial', 'Failure') })
    if ($failedUpdates.Count -gt 0) {
        return [pscustomobject][ordered]@{
            Decision = 'FallbackScan'
            Status = 'Partial'
            Message = '引擎或病毒库更新未全部完成，已验证本地 ClamAV 可用，将使用本地引擎和病毒库继续查杀。'
            FailedUpdates = $failedUpdates
        }
    }

    return [pscustomobject][ordered]@{
        Decision = 'UpdatedScan'
        Status = 'Success'
        Message = '引擎和病毒库已更新，将使用当前版本继续查杀。'
        FailedUpdates = @()
    }
}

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

Set-StrictMode -Version Latest

function Get-DefenderConfigurationArrayProperty {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][object]$Configuration,
        [Parameter(Mandatory = $true)][string]$Name
    )

    $property = $Configuration.PSObject.Properties[$Name]
    if ($null -eq $property -or $null -eq $property.Value) {
        return @()
    }
    return @($property.Value)
}

function Get-DefenderInstalledApplications {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [string]$ConfigDirectory,
        [switch]$ReportOnly
    )

    $configuration = Get-DefenderConfiguration -ToolRoot $ToolRoot -Name 'MigrationAllowlist.json' -ConfigDirectory $ConfigDirectory
    $acknowledgedNames = @{}
    foreach ($acknowledgement in @(Get-DefenderConfigurationArrayProperty -Configuration $configuration -Name 'manualReinstallAcknowledgements')) {
        if (-not [string]::IsNullOrWhiteSpace([string]$acknowledgement)) {
            $acknowledgedNames[[string]$acknowledgement] = $true
        }
    }

    $uninstallRoots = @(
        'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*',
        'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*',
        'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*',
        'HKCU:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*'
    )
    $applications = @()
    $seen = @{}
    $systemDriveRoot = $env:SystemDrive + [System.IO.Path]::DirectorySeparatorChar

    foreach ($uninstallRoot in $uninstallRoots) {
        Write-DefenderLog -Component 'MigrationAudit' -Message ('读取已安装程序注册表项：{0}' -f $uninstallRoot) -ReportOnly:$ReportOnly
        foreach ($item in @(Get-ItemProperty -Path $uninstallRoot -ErrorAction SilentlyContinue)) {
            $nameProperty = $item.PSObject.Properties['DisplayName']
            $systemComponentProperty = $item.PSObject.Properties['SystemComponent']
            $installLocationProperty = $item.PSObject.Properties['InstallLocation']
            $publisherProperty = $item.PSObject.Properties['Publisher']
            $versionProperty = $item.PSObject.Properties['DisplayVersion']
            $name = if ($null -eq $nameProperty) { '' } else { [string]$nameProperty.Value }
            $isSystemComponent = $null -ne $systemComponentProperty -and [string]$systemComponentProperty.Value -eq '1'
            if ([string]::IsNullOrWhiteSpace($name) -or $isSystemComponent) {
                continue
            }

            $installLocation = if ($null -eq $installLocationProperty) { '' } else { [string]$installLocationProperty.Value }
            Write-DefenderLog -Component 'MigrationAudit' -Message ('检查已安装程序：name={0} location={1}' -f $name, $installLocation) -ReportOnly:$ReportOnly
            $key = $name + '|' + $installLocation
            if ($seen.ContainsKey($key)) {
                continue
            }
            $seen[$key] = $true

            $onSystemDrive = $false
            if (-not [string]::IsNullOrWhiteSpace($installLocation)) {
                try {
                    $onSystemDrive = Test-DefenderPathWithinRoot -Candidate $installLocation -Root $systemDriveRoot
                }
                catch {
                    $onSystemDrive = $false
                }
            }

            $classification = if ($onSystemDrive) { 'ManualReinstallRequired' } elseif ([string]::IsNullOrWhiteSpace($installLocation)) { 'UnknownInstallLocation' } else { 'InstalledOutsideSystemDrive' }
            $acknowledged = $onSystemDrive -and $acknowledgedNames.ContainsKey($name)
            $applications += [pscustomobject][ordered]@{
                Name            = $name
                Publisher       = if ($null -eq $publisherProperty) { '' } else { [string]$publisherProperty.Value }
                Version         = if ($null -eq $versionProperty) { '' } else { [string]$versionProperty.Value }
                InstallLocation = $installLocation
                Classification  = $classification
                Acknowledged    = $acknowledged
            }
        }
    }

    return ($applications | Sort-Object Name, InstallLocation)
}

function Get-DefenderPortableCandidates {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [string]$ConfigDirectory,
        [string]$SystemDriveRoot = ($env:SystemDrive + '\'),
        [string]$DestinationDriveRoot = 'D:\'
    )

    $configuration = Get-DefenderConfiguration -ToolRoot $ToolRoot -Name 'MigrationAllowlist.json' -ConfigDirectory $ConfigDirectory
    $candidates = @()
    $seenSources = @{}

    foreach ($entry in @(Get-DefenderConfigurationArrayProperty -Configuration $configuration -Name 'candidates')) {
        $name = if ($null -ne $entry.PSObject.Properties['name']) { [string]$entry.name } else { '' }
        $sourcePath = if ($null -ne $entry.PSObject.Properties['sourcePath']) { [string]$entry.sourcePath } else { '' }
        $targetPath = if ($null -ne $entry.PSObject.Properties['targetPath']) { [string]$entry.targetPath } else { '' }
        $status = 'Eligible'
        $reason = 'Candidate passed safety checks.'
        [Int64]$byteCount = 0
        Write-DefenderLog -Component 'MigrationAudit' -Message ('检查迁移候选：name={0} source={1} target={2}' -f $name, $sourcePath, $targetPath)

        try {
            if ([string]::IsNullOrWhiteSpace($name) -or [string]::IsNullOrWhiteSpace($sourcePath) -or [string]::IsNullOrWhiteSpace($targetPath)) {
                throw 'Candidate requires name, sourcePath, and targetPath.'
            }
            $sourcePath = Resolve-DefenderPath -Path $sourcePath -RequireExisting
            $targetPath = Resolve-DefenderPath -Path $targetPath
            if (-not (Test-Path -LiteralPath $sourcePath -PathType Container)) {
                throw 'Source path must be an existing directory.'
            }
            if (-not (Test-DefenderPathWithinRoot -Candidate $sourcePath -Root $SystemDriveRoot)) {
                throw 'Source path must be located on the system drive.'
            }
            if (-not (Test-DefenderPathWithinRoot -Candidate $targetPath -Root $DestinationDriveRoot)) {
                throw 'Target path must be located on D:.'
            }
            if (Test-DefenderProtectedPath -Path $sourcePath) {
                throw 'Source path is protected and cannot be migrated.'
            }
            if (Test-DefenderTreeHasReparsePoint -RootPath $sourcePath) {
                throw 'Source tree contains a reparse point and cannot be migrated.'
            }
            if ($seenSources.ContainsKey($sourcePath)) {
                throw 'The same source path appears more than once in the allowlist.'
            }
            $seenSources[$sourcePath] = $true
            if (Test-Path -LiteralPath $targetPath) {
                throw 'Target path already exists.'
            }
            $byteCount = Get-DefenderDirectoryByteCount -Path $sourcePath
        }
        catch {
            $status = 'Excluded'
            $reason = $_.Exception.Message
        }

        Write-DefenderLog -Component 'MigrationAudit' -Message ('迁移候选检查完成：name={0} status={1} bytes={2} reason={3}' -f $name, $status, $byteCount, $reason)

        $candidates += [pscustomobject][ordered]@{
            Name       = $name
            SourcePath = $sourcePath
            TargetPath = $targetPath
            Status     = $status
            Reason     = $reason
            ByteCount  = $byteCount
        }
    }

    return $candidates
}

function Get-DefenderMigrationAudit {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [string]$ConfigDirectory
    )

    $applications = @(Get-DefenderInstalledApplications -ToolRoot $ToolRoot -ConfigDirectory $ConfigDirectory)
    $portableCandidates = @(Get-DefenderPortableCandidates -ToolRoot $ToolRoot -ConfigDirectory $ConfigDirectory)
    $manualItems = @($applications | Where-Object { $_.Classification -eq 'ManualReinstallRequired' })
    $unacknowledged = @($manualItems | Where-Object { -not $_.Acknowledged })
    $pendingCandidates = @($portableCandidates | Where-Object { $_.Status -eq 'Eligible' })

    return [pscustomobject][ordered]@{
        Applications                    = $applications
        PortableCandidates              = $portableCandidates
        ManualReinstallRequiredCount    = $manualItems.Count
        UnacknowledgedInstalledCount    = $unacknowledged.Count
        PendingPortableCandidatesCount  = $pendingCandidates.Count
        ReadyForCleanup                 = ($unacknowledged.Count -eq 0 -and $pendingCandidates.Count -eq 0)
    }
}

function Get-DefenderMigrationPreflight {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [string]$ConfigDirectory
    )

    $audit = Get-DefenderMigrationAudit -ToolRoot $ToolRoot -ConfigDirectory $ConfigDirectory
    $preflight = @()
    foreach ($candidate in @($audit.PortableCandidates)) {
        $availableBytes = if ($candidate.Status -eq 'Eligible') { Get-DefenderAvailableBytes -Path $candidate.TargetPath } else { $null }
        $requiredBytes = if ($candidate.Status -eq 'Eligible') { ([Int64]$candidate.ByteCount * 2) + 268435456 } else { $null }
        $spaceStatus = if ($candidate.Status -ne 'Eligible') { 'NotChecked' } elseif ($availableBytes -gt $requiredBytes) { 'EnoughSpace' } else { 'InsufficientSpace' }
        $preflight += [pscustomobject][ordered]@{
            Name           = $candidate.Name
            SourcePath     = $candidate.SourcePath
            TargetPath     = $candidate.TargetPath
            CandidateStatus = $candidate.Status
            ByteCount      = $candidate.ByteCount
            AvailableBytes = $availableBytes
            RequiredBytes  = $requiredBytes
            SpaceStatus    = $spaceStatus
            Reason         = $candidate.Reason
        }
    }

    return [pscustomobject][ordered]@{
        Audit     = $audit
        Candidates = $preflight
    }
}

function Test-DefenderSoftwareDirectoryExecutable {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Path)

    foreach ($directory in @($Path, (Join-Path $Path 'bin'))) {
        if (-not (Test-Path -LiteralPath $directory -PathType Container)) { continue }
        if (Get-ChildItem -LiteralPath $directory -Filter '*.exe' -File -ErrorAction SilentlyContinue | Select-Object -First 1) {
            return $true
        }
    }
    return $false
}

function New-DefenderSoftwareDirectoryEntry {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)][string]$Parent,
        [object[]]$RegistryMatches = @(),
        [string]$TargetDriveRoot,
        [Int64]$MinimumBytes = 0
    )

    $directory = Get-Item -LiteralPath $Path -ErrorAction Stop
    $isLink = [bool](Test-DefenderReparsePoint -Path $Path)
    if ($isLink -and $RegistryMatches.Count -eq 0) { return $null }

    [Int64]$byteCount = 0
    if (-not $isLink) {
        try { $byteCount = [Int64](Get-DefenderDirectoryByteCount -Path $Path -SummaryOnly) }
        catch {
            Write-DefenderLog -Component 'SoftwareMoveAudit' -Message ('目录大小统计失败：path={0} reason={1}' -f $Path, $_.Exception.Message) -ReportOnly
        }
    }
    if ($RegistryMatches.Count -eq 0 -and $byteCount -lt $MinimumBytes) { return $null }

    $suggestion = if ($isLink) { 'Already redirected (skip)' }
        elseif ($byteCount -ge 1073741824) { 'Move first (over 1 GB)' }
        elseif ($byteCount -ge 268435456) { 'Consider moving (over 256 MB)' }
        else { 'Small, may stay' }

    $recommendedDestination = $null
    if (-not [string]::IsNullOrWhiteSpace($TargetDriveRoot)) {
        $sourceRootName = Split-Path -Leaf $Parent.TrimEnd('\')
        $destinationFolder = if ($sourceRootName -ieq 'Program Files (x86)') { 'Program Files (x86)' } elseif ($sourceRootName -ieq 'Program Files') { 'Program Files' } else { 'Programs' }
        $recommendedDestination = Join-Path (Join-Path $TargetDriveRoot $destinationFolder) $directory.Name
        Write-DefenderLog -Component 'SoftwareMoveAudit' -Message ('推荐目录：source={0} destination={1}' -f $Path, $recommendedDestination) -ReportOnly
    }

    $registeredLocations = @($RegistryMatches | ForEach-Object { $_.InstallLocation } | Sort-Object -Unique)
    Write-DefenderLog -Component 'SoftwareMoveAudit' -Message ('应用目录：path={0} registryLocations={1} bytes={2}' -f $Path, ($registeredLocations -join '; '), $byteCount) -ReportOnly
    Write-DefenderLog -Component 'SoftwareMoveAudit' -Message ('已安装应用目录：{0}' -f $Path)

    return [pscustomobject][ordered]@{
        Name                   = if ($RegistryMatches.Count -gt 0) { [string]$RegistryMatches[0].Name } else { $directory.Name }
        Path                   = $Path
        Parent                 = $Parent
        ByteCount              = $byteCount
        Megabytes              = [math]::Round($byteCount / 1MB, 1)
        IsLink                 = $isLink
        Suggestion             = $suggestion
        RecommendedDestination = $recommendedDestination
        RegisteredApplications = @($RegistryMatches | ForEach-Object { $_.Name } | Sort-Object -Unique)
        RegisteredLocations    = $registeredLocations
    }
}

function Get-DefenderSoftwareDirectoryScan {
    [CmdletBinding()]
    param(
        [string[]]$Roots,
        [string[]]$ExcludeNamePatterns,
        [int]$MinimumMegabytes = 50,
        [string]$TargetDrive,
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [string]$ConfigDirectory
    )

    $targetDriveRoot = $null
    if (-not [string]::IsNullOrWhiteSpace($TargetDrive)) {
        $targetPath = Resolve-DefenderPath -Path $TargetDrive
        $targetDriveInfo = New-Object System.IO.DriveInfo($targetPath)
        if (-not $targetDriveInfo.IsReady -or $targetDriveInfo.DriveType -ne [System.IO.DriveType]::Fixed) {
            throw "Software move recommendation target must be a ready fixed drive: $TargetDrive"
        }
        if ($targetDriveInfo.Name.Substring(0, 1).ToUpperInvariant() -eq $env:SystemDrive.Substring(0, 1).ToUpperInvariant()) {
            throw 'Software move recommendation target cannot be the system drive.'
        }
        $targetDriveRoot = $targetDriveInfo.Name
        Write-DefenderLog -Component 'SoftwareMoveAudit' -Message ('推荐目标盘已选择：{0}' -f $targetDriveRoot) -ReportOnly
    }

    $defaultRoots = @(
        (Join-Path $env:SystemDrive 'Program Files'),
        (Join-Path $env:SystemDrive 'Program Files (x86)'),
        (Join-Path $env:LOCALAPPDATA 'Programs')
    ) | Where-Object { -not [string]::IsNullOrWhiteSpace($_) } | Select-Object -Unique
    if ($null -eq $Roots -or @($Roots).Count -eq 0) {
        $Roots = $defaultRoots
    }

    # Windows itself, Microsoft plumbing and GPU/storage vendors are not "moveable software".
    $defaultExcludePatterns = @(
        'Microsoft*', 'Windows*', 'Common Files', 'WindowsApps', 'Windows Defender*',
        'Windows Kits', 'Windows Mail', 'Windows Media Player', 'Windows NT',
        'Windows Portable Devices', 'Windows Sidebar', 'WindowsPowerShell',
        'Internet Explorer', 'ModifiableWindowsApps', 'Uninstall Information',
        'MSBuild', 'dotnet', 'Reference Assemblies', 'MSECache', 'DriverStore',
        'Intel*', 'NVIDIA*', 'AMD*', 'Realtek*'
    )
    if ($null -eq $ExcludeNamePatterns -or @($ExcludeNamePatterns).Count -eq 0) {
        $ExcludeNamePatterns = $defaultExcludePatterns
    }

    [Int64]$minimumBytes = [Int64]$MinimumMegabytes * 1MB
    $entries = @()
    $directorySources = @{}
    $registeredByDirectory = @{}
    $installedApplications = @(Get-DefenderInstalledApplications -ToolRoot $ToolRoot -ConfigDirectory $ConfigDirectory -ReportOnly)

    foreach ($application in $installedApplications) {
        if ([string]::IsNullOrWhiteSpace($application.InstallLocation)) { continue }
        try {
            $rawRegisteredPath = $application.InstallLocation.Trim().Trim('"')
            if (-not [IO.Path]::IsPathRooted([Environment]::ExpandEnvironmentVariables($rawRegisteredPath))) { continue }
            $registeredPath = Resolve-DefenderPath -Path $rawRegisteredPath -RequireExisting
            if (-not (Test-Path -LiteralPath $registeredPath -PathType Container)) { continue }
            if (-not (Test-DefenderPathWithinRoot -Candidate $registeredPath -Root ($env:SystemDrive + '\'))) { continue }
            if (Test-DefenderPathWithinRoot -Candidate $registeredPath -Root (Join-Path $env:SystemDrive 'Windows')) { continue }
            if ((Get-ComparableDefenderPath -Path $registeredPath) -eq (Get-ComparableDefenderPath -Path ($env:SystemDrive + '\'))) { continue }
            $broadRoots = @($env:USERPROFILE, $env:LOCALAPPDATA, $env:APPDATA, $env:ProgramData, $env:ProgramFiles, [Environment]::GetEnvironmentVariable('ProgramFiles(x86)'))
            if (@($broadRoots | Where-Object { -not [string]::IsNullOrWhiteSpace($_) -and (Get-ComparableDefenderPath -Path $_) -eq (Get-ComparableDefenderPath -Path $registeredPath) }).Count -gt 0) { continue }
            $directoryPath = $registeredPath
            $directoryParent = Split-Path -Parent $registeredPath
            foreach ($root in @($Roots)) {
                if ([string]::IsNullOrWhiteSpace($root) -or -not (Test-DefenderPathWithinRoot -Candidate $registeredPath -Root $root)) { continue }
                $relative = $registeredPath.Substring((Get-ComparableDefenderPath -Path $root).Length).TrimStart('\')
                if ([string]::IsNullOrWhiteSpace($relative)) { $directoryPath = ''; break }
                $directoryPath = Get-ComparableDefenderPath -Path (Join-Path $root ($relative.Split('\')[0]))
                $directoryParent = $root
                break
            }
            if ([string]::IsNullOrWhiteSpace($directoryPath)) { continue }
            $directoryPath = Get-ComparableDefenderPath -Path $directoryPath
            $directoryName = Split-Path -Leaf $directoryPath
            if (@($ExcludeNamePatterns | Where-Object { $directoryName -like $_ }).Count -gt 0) { continue }
            if (-not $directorySources.ContainsKey($directoryPath)) {
                $directorySources[$directoryPath] = [pscustomobject]@{ Path = $directoryPath; Parent = $directoryParent }
            }
            if (-not $registeredByDirectory.ContainsKey($directoryPath)) { $registeredByDirectory[$directoryPath] = @() }
            $registeredByDirectory[$directoryPath] += $application
        }
        catch {
            Write-DefenderLog -Component 'SoftwareMoveAudit' -Message ('注册表安装目录无效：name={0} location={1} reason={2}' -f $application.Name, $application.InstallLocation, $_.Exception.Message) -ReportOnly
        }
    }

    foreach ($root in @($Roots)) {
        if ([string]::IsNullOrWhiteSpace($root) -or -not (Test-Path -LiteralPath $root -PathType Container)) {
            continue
        }

        foreach ($directory in @(Get-ChildItem -LiteralPath $root -Directory -Force -ErrorAction SilentlyContinue)) {
            Write-DefenderLog -Component 'SoftwareMoveAudit' -Message ('检查目录：{0}' -f $directory.FullName) -ReportOnly
            $excluded = $false
            foreach ($pattern in @($ExcludeNamePatterns)) {
                if ($directory.Name -like $pattern) { $excluded = $true; break }
            }
            if ($excluded) { continue }

            $directoryPath = Get-ComparableDefenderPath -Path $directory.FullName
            if ($directorySources.ContainsKey($directoryPath)) { continue }
            try { if (Test-DefenderReparsePoint -Path $directoryPath) { continue } }
            catch {
                Write-DefenderLog -Component 'SoftwareMoveAudit' -Message ('目录不可访问：path={0} reason={1}' -f $directoryPath, $_.Exception.Message) -ReportOnly
                continue
            }
            if (-not (Test-DefenderSoftwareDirectoryExecutable -Path $directoryPath)) { continue }
            $directorySources[$directoryPath] = [pscustomobject]@{ Path = $directoryPath; Parent = $root }
        }
    }

    foreach ($directoryPath in @($directorySources.Keys | Sort-Object)) {
        $source = $directorySources[$directoryPath]
        $registryMatches = if ($registeredByDirectory.ContainsKey($directoryPath)) { @($registeredByDirectory[$directoryPath]) } else { @() }
        try {
            $entry = New-DefenderSoftwareDirectoryEntry -Path $source.Path -Parent $source.Parent -RegistryMatches $registryMatches -TargetDriveRoot $targetDriveRoot -MinimumBytes $minimumBytes
            if ($null -ne $entry) { $entries += $entry }
        }
        catch {
            Write-DefenderLog -Component 'SoftwareMoveAudit' -Message ('应用目录扫描失败：path={0} reason={1}' -f $source.Path, $_.Exception.Message) -ReportOnly
        }
    }

    return @($entries | Sort-Object -Property ByteCount -Descending)
}

Set-StrictMode -Version Latest

function ConvertTo-DefenderSafeName {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Name)

    $invalidCharacters = [System.IO.Path]::GetInvalidFileNameChars()
    $safeName = $Name
    foreach ($invalidCharacter in $invalidCharacters) {
        $safeName = $safeName.Replace([string]$invalidCharacter, '_')
    }
    if ([string]::IsNullOrWhiteSpace($safeName)) {
        return 'unnamed'
    }
    return $safeName
}

function Get-DefenderMigrationQuarantinePath {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][string]$RunId,
        [Parameter(Mandatory = $true)][string]$CandidateName
    )

    $quarantineRoot = Ensure-DefenderDirectory -Path (Join-Path $ToolRoot 'runtimes\quarantine\migration')
    $runRoot = Ensure-DefenderDirectory -Path (Join-Path $quarantineRoot $RunId)
    $candidateRoot = Join-Path $runRoot (ConvertTo-DefenderSafeName -Name $CandidateName)
    if (Test-Path -LiteralPath $candidateRoot) {
        throw "Migration quarantine path already exists: $candidateRoot"
    }
    return $candidateRoot
}

function Invoke-DefenderPortableMigration {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][object]$Candidate,
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][string]$RunId
    )

    if ($Candidate.Status -ne 'Eligible') {
        return New-DefenderResult -Component 'Migration' -Status 'Skipped' -Message "Candidate is not eligible: $($Candidate.Name)" -Data $Candidate
    }

    try {
        Write-DefenderLog -Component 'Migration' -Message ('迁移开始：source={0} target={1}' -f $Candidate.SourcePath, $Candidate.TargetPath)
        $requiredBytes = ([Int64]$Candidate.ByteCount * 2) + 268435456
        $availableBytes = Get-DefenderAvailableBytes -Path $Candidate.TargetPath
        if ($availableBytes -lt $requiredBytes) {
            throw "D: does not have enough free space. Required: $requiredBytes bytes; available: $availableBytes bytes."
        }
        if (Test-Path -LiteralPath $Candidate.TargetPath) {
            throw "Target path already exists: $($Candidate.TargetPath)"
        }
        if (-not (Test-Path -LiteralPath $Candidate.SourcePath -PathType Container)) {
            throw "Source directory no longer exists: $($Candidate.SourcePath)"
        }
        if (Test-DefenderTreeHasReparsePoint -RootPath $Candidate.SourcePath) {
            throw 'Source tree contains a reparse point and cannot be migrated.'
        }

        $sourceManifest = @(Get-DefenderFileManifest -RootPath $Candidate.SourcePath)
        Write-DefenderLog -Component 'Migration' -Message ('源文件清单完成：root={0} files={1}' -f $Candidate.SourcePath, $sourceManifest.Count)
        $targetParent = Split-Path -Parent $Candidate.TargetPath
        Ensure-DefenderDirectory -Path $targetParent | Out-Null
        Write-DefenderLog -Component 'Migration' -Message ('开始复制目录：source={0} target={1}' -f $Candidate.SourcePath, $Candidate.TargetPath)
        Copy-Item -LiteralPath $Candidate.SourcePath -Destination $Candidate.TargetPath -Recurse -Force -ErrorAction Stop
        Write-DefenderLog -Component 'Migration' -Message ('目录复制命令完成：source={0} target={1}' -f $Candidate.SourcePath, $Candidate.TargetPath)
        $targetManifest = @(Get-DefenderFileManifest -RootPath $Candidate.TargetPath)
        if (-not (Test-DefenderFileManifestMatch -Expected $sourceManifest -Actual $targetManifest)) {
            throw 'Target file manifest does not match the source; source directory was retained.'
        }
        Write-DefenderLog -Component 'Migration' -Message ('目标清单校验通过：root={0} files={1}' -f $Candidate.TargetPath, $targetManifest.Count)

        $quarantinePath = Get-DefenderMigrationQuarantinePath -ToolRoot $ToolRoot -RunId $RunId -CandidateName $Candidate.Name
        Move-Item -LiteralPath $Candidate.SourcePath -Destination $quarantinePath -ErrorAction Stop
        Write-DefenderLog -Component 'Migration' -Message ('原目录已移入隔离区：source={0} quarantine={1}' -f $Candidate.SourcePath, $quarantinePath)
        if (-not (Test-Path -LiteralPath $quarantinePath -PathType Container)) {
            throw 'Source directory could not be verified in quarantine; inspect the report before any retry.'
        }

        return New-DefenderResult -Component 'Migration' -Status 'Success' -Message "Migrated and quarantined: $($Candidate.Name)" -Data ([pscustomobject][ordered]@{
            Name            = $Candidate.Name
            SourcePath      = $Candidate.SourcePath
            TargetPath      = $Candidate.TargetPath
            QuarantinePath  = $quarantinePath
            FileCount       = $sourceManifest.Count
            ByteCount       = $Candidate.ByteCount
        })
    }
    catch {
        Write-DefenderLog -Level ERROR -Component 'Migration' -Message ('迁移失败：source={0} target={1} reason={2}' -f $Candidate.SourcePath, $Candidate.TargetPath, $_.Exception.Message)
        if (Test-Path -LiteralPath $Candidate.TargetPath -PathType Container) {
            foreach ($partialFile in @(Get-DefenderSafeFiles -RootPath $Candidate.TargetPath)) {
                Write-DefenderLog -Level WARN -Component 'Migration' -Message ('失败后发现部分目标文件：{0}' -f $partialFile.FullName)
            }
        }
        return New-DefenderResult -Component 'Migration' -Status 'Failure' -Message $_.Exception.Message -Data ([pscustomobject][ordered]@{
            Name       = $Candidate.Name
            SourcePath = $Candidate.SourcePath
            TargetPath = $Candidate.TargetPath
        })
    }
}

function Invoke-DefenderApprovedMigrations {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][string]$RunId,
        [string]$ConfigDirectory
    )

    $audit = Get-DefenderMigrationAudit -ToolRoot $ToolRoot -ConfigDirectory $ConfigDirectory
    $eligibleCandidates = @($audit.PortableCandidates | Where-Object { $_.Status -eq 'Eligible' })
    if ($eligibleCandidates.Count -eq 0) {
        return @(
            New-DefenderResult -Component 'Migration' -Status 'Skipped' -Message 'No eligible portable candidates are configured.' -Data $audit
        )
    }

    $results = @()
    foreach ($candidate in $eligibleCandidates) {
        $results += Invoke-DefenderPortableMigration -Candidate $candidate -ToolRoot $ToolRoot -RunId $RunId
    }
    return $results
}

function Get-DefenderUserDataTargets {
    [CmdletBinding()]
    param()

    $profileRoot = $env:USERPROFILE

    # The authoritative locations live in HKCU User Shell Folders and may be
    # redirected (OneDrive, another drive, localised folder names).
    $shellFolderKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders'
    $shellFolders = @{}
    try {
        $properties = Get-ItemProperty -LiteralPath $shellFolderKey -ErrorAction Stop
        foreach ($property in @($properties.PSObject.Properties)) {
            if ($property.Name -notmatch '^PS') {
                $shellFolders[$property.Name] = [string]$property.Value
            }
        }
    }
    catch {
        # Fall through to the .NET / known-folder fallbacks below.
    }

    $candidates = @(
        [pscustomobject]@{ Label = 'Desktop';   Folder = 'Desktop';   ShellName = 'Desktop';                                 Fallback = [Environment]::GetFolderPath('Desktop') }
        [pscustomobject]@{ Label = 'Downloads'; Folder = 'Downloads'; ShellName = '{374DE290-123F-4565-9164-39C4925E467B}'; Fallback = (Join-Path $profileRoot 'Downloads') }
        [pscustomobject]@{ Label = 'Documents'; Folder = 'Documents'; ShellName = 'Personal';                               Fallback = [Environment]::GetFolderPath('MyDocuments') }
        [pscustomobject]@{ Label = 'Favorites'; Folder = 'Favorites'; ShellName = 'Favorites';                               Fallback = [Environment]::GetFolderPath('Favorites') }
        [pscustomobject]@{ Label = 'Pictures';  Folder = 'Pictures';  ShellName = 'My Pictures';                             Fallback = [Environment]::GetFolderPath('MyPictures') }
        [pscustomobject]@{ Label = 'Music';     Folder = 'Music';     ShellName = 'My Music';                                Fallback = [Environment]::GetFolderPath('MyMusic') }
        [pscustomobject]@{ Label = 'Videos';    Folder = 'Videos';    ShellName = 'My Video';                                Fallback = [Environment]::GetFolderPath('MyVideos') }
    )

    $targets = @()
    foreach ($candidate in $candidates) {
        $path = ''
        if ($shellFolders.ContainsKey($candidate.ShellName)) {
            $configured = $shellFolders[$candidate.ShellName]
            if (-not [string]::IsNullOrWhiteSpace($configured)) {
                $path = [Environment]::ExpandEnvironmentVariables($configured)
            }
        }
        if ([string]::IsNullOrWhiteSpace($path)) {
            $path = [string]$candidate.Fallback
        }
        if ([string]::IsNullOrWhiteSpace($path)) {
            $path = Join-Path $profileRoot $candidate.Folder
        }
        $targets += [pscustomobject][ordered]@{
            Label     = $candidate.Label
            Folder    = $candidate.Folder
            ShellName = $candidate.ShellName
            Path      = $path
        }
    }
    return $targets
}

function Get-DefenderKnownFolderRegistryState {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Name)

    $subKeys = @(
        'Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders',
        'Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders'
    )
    $states = @()
    foreach ($subKeyPath in $subKeys) {
        $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($subKeyPath, $false)
        try {
            $exists = $null -ne $key -and @($key.GetValueNames()) -contains $Name
            $value = $null
            $kind = $null
            if ($exists) {
                $value = [string]$key.GetValue($Name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
                $kind = $key.GetValueKind($Name)
            }
            $states += [pscustomobject][ordered]@{
                SubKeyPath = $subKeyPath
                Name       = $Name
                Exists     = $exists
                Value      = $value
                Kind       = $kind
            }
        }
        finally {
            if ($null -ne $key) { $key.Close() }
        }
    }
    return $states
}

function Restore-DefenderKnownFolderRegistryState {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][object[]]$States)

    foreach ($state in $States) {
        $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey([string]$state.SubKeyPath)
        try {
            if ($state.Exists) {
                $key.SetValue([string]$state.Name, [string]$state.Value, [Microsoft.Win32.RegistryValueKind]$state.Kind)
            }
            else {
                $key.DeleteValue([string]$state.Name, $false)
            }
        }
        finally {
            if ($null -ne $key) { $key.Close() }
        }
    }
}

function Set-DefenderKnownFolderRegistryPath {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$Name,
        [Parameter(Mandatory = $true)][string]$Path
    )

    $resolvedPath = Resolve-DefenderPath -Path $Path
    $states = @(Get-DefenderKnownFolderRegistryState -Name $Name)
    try {
        foreach ($state in $states) {
            $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey([string]$state.SubKeyPath)
            try {
                $kind = if ($state.SubKeyPath -like '*\User Shell Folders') {
                    [Microsoft.Win32.RegistryValueKind]::ExpandString
                }
                else {
                    [Microsoft.Win32.RegistryValueKind]::String
                }
                $key.SetValue($Name, $resolvedPath, $kind)
            }
            finally {
                if ($null -ne $key) { $key.Close() }
            }
        }

        foreach ($state in $states) {
            $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey([string]$state.SubKeyPath, $false)
            try {
                if ($null -eq $key -or @($key.GetValueNames()) -notcontains $Name) {
                    throw "Registry verification failed: missing $Name in $($state.SubKeyPath)."
                }
                $actual = [string]$key.GetValue($Name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
                $expandedActual = [Environment]::ExpandEnvironmentVariables($actual)
                if ((Get-ComparableDefenderPath -Path $expandedActual) -ne (Get-ComparableDefenderPath -Path $resolvedPath)) {
                    throw "Registry verification failed for $Name in $($state.SubKeyPath): $actual"
                }
            }
            finally {
                if ($null -ne $key) { $key.Close() }
            }
        }
        Write-DefenderLog -Component 'UserDataMigration' -Message ('注册表路径已写入并回读验证：name={0} path={1}' -f $Name, $resolvedPath)
    }
    catch {
        $failure = $_
        try {
            Restore-DefenderKnownFolderRegistryState -States $states
            Write-DefenderLog -Level WARN -Component 'UserDataMigration' -Message ('注册表校验失败，已恢复迁移前值：name={0}' -f $Name)
        }
        catch {
            Write-DefenderLog -Level ERROR -Component 'UserDataMigration' -Message ('注册表回滚失败：name={0} reason={1}' -f $Name, $_.Exception.Message)
        }
        throw $failure
    }
}

function Get-DefenderReparsePointTarget {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Path)

    if (-not ('DefenderMigrationNativeMethods' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

public static class DefenderMigrationNativeMethods
{
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern SafeFileHandle CreateFile(string path, uint access, uint share, IntPtr security, uint creation, uint flags, IntPtr template);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern uint GetFinalPathNameByHandle(SafeFileHandle handle, StringBuilder path, uint length, uint flags);
}
'@ -ErrorAction Stop | Out-Null
    }

    $handle = [DefenderMigrationNativeMethods]::CreateFile($Path, 0, 7, [IntPtr]::Zero, 3, 0x02000000, [IntPtr]::Zero)
    if ($null -eq $handle -or $handle.IsInvalid) {
        $errorCode = [Runtime.InteropServices.Marshal]::GetLastWin32Error()
        throw "Could not resolve the migrated folder link (Win32 error $errorCode): $Path"
    }
    try {
        $buffer = New-Object System.Text.StringBuilder(32768)
        $length = [DefenderMigrationNativeMethods]::GetFinalPathNameByHandle($handle, $buffer, [uint32]$buffer.Capacity, 0)
        if ($length -eq 0 -or $length -ge $buffer.Capacity) {
            $errorCode = [Runtime.InteropServices.Marshal]::GetLastWin32Error()
            throw "Could not read the migrated folder link target (Win32 error $errorCode): $Path"
        }
        $target = $buffer.ToString()
        if ($target.StartsWith('\\?\UNC\', [StringComparison]::OrdinalIgnoreCase)) {
            return '\\' + $target.Substring(8)
        }
        if ($target.StartsWith('\\?\', [StringComparison]::OrdinalIgnoreCase)) {
            return $target.Substring(4)
        }
        return $target
    }
    finally {
        $handle.Dispose()
    }
}

function Assert-DefenderNoReparseAncestor {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Path)

    $currentPath = Resolve-DefenderPath -Path $Path
    while (-not [string]::IsNullOrWhiteSpace($currentPath)) {
        if (Test-Path -LiteralPath $currentPath) {
            if (-not (Test-Path -LiteralPath $currentPath -PathType Container)) {
                throw "Destination path component is not a directory: $currentPath"
            }
            if (Test-DefenderReparsePoint -Path $currentPath) {
                throw "Destination path traverses a reparse point and was left unchanged: $currentPath"
            }
        }
        $parentPath = Split-Path -Parent $currentPath
        if ([string]::IsNullOrWhiteSpace($parentPath) -or (Get-ComparableDefenderPath -Path $parentPath) -eq (Get-ComparableDefenderPath -Path $currentPath)) {
            break
        }
        $currentPath = $parentPath
    }
}

function Invoke-DefenderUserDataMigration {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$TargetDriveRoot,
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [string]$RunId = 'ad-hoc',
        [switch]$Apply
    )

    $resolvedTargetRoot = Resolve-DefenderPath -Path $TargetDriveRoot
    $driveRoot = [System.IO.Path]::GetPathRoot($resolvedTargetRoot)
    if ([string]::IsNullOrWhiteSpace($driveRoot)) {
        throw "Cannot resolve the destination drive from: $TargetDriveRoot"
    }

    $systemDriveRoot = $env:SystemDrive + '\'
    if ((Get-ComparableDefenderPath -Path $driveRoot) -eq (Get-ComparableDefenderPath -Path $systemDriveRoot)) {
        throw 'The destination drive must not be the system drive.'
    }

    $userFolderName = Split-Path -Leaf $env:USERPROFILE
    $targetBase = Join-Path (Join-Path $driveRoot 'UserData') $userFolderName
    $results = @()

    foreach ($item in @(Get-DefenderUserDataTargets)) {
        $sourcePath = $item.Path
        $targetPath = Join-Path $targetBase $item.Folder
        Write-DefenderLog -Component 'UserDataMigration' -Message ('检查用户目录：label={0} source={1} target={2}' -f $item.Label, $sourcePath, $targetPath)
        Assert-DefenderNoReparseAncestor -Path $targetPath

        if (-not (Test-Path -LiteralPath $sourcePath)) {
            if (Test-Path -LiteralPath $targetPath -PathType Container) {
                if ($Apply) {
                    Set-DefenderKnownFolderRegistryPath -Name $item.ShellName -Path $targetPath
                }
                $results += New-DefenderResult -Component 'UserDataMigration' -Status $(if ($Apply) { 'Success' } else { 'Preview' }) -Message $(if ($Apply) { "$($item.Label): source is absent and the existing target was registered and verified." } else { "$($item.Label): source is absent and the target already exists; execution will register and verify it." }) -Data ([pscustomobject][ordered]@{
                    Label = $item.Label; SourcePath = $sourcePath; TargetPath = $targetPath; AlreadyOnTarget = $true; SourceExists = $false; RegistryVerified = [bool]$Apply
                })
                continue
            }
            $results += New-DefenderResult -Component 'UserDataMigration' -Status 'Skipped' -Message "$($item.Label): source folder does not exist; skipped." -Data ([pscustomobject][ordered]@{
                Label = $item.Label; SourcePath = $sourcePath; TargetPath = $targetPath
            })
            continue
        }

        try {
            $sourceComparable = Get-ComparableDefenderPath -Path $sourcePath
            $targetComparable = Get-ComparableDefenderPath -Path $targetPath
            if ($sourceComparable -eq $targetComparable) {
                if ($Apply) {
                    Set-DefenderKnownFolderRegistryPath -Name $item.ShellName -Path $targetPath
                }
                $results += New-DefenderResult -Component 'UserDataMigration' -Status $(if ($Apply) { 'Success' } else { 'Preview' }) -Message $(if ($Apply) { "$($item.Label): already on the target drive; registry paths verified." } else { "$($item.Label): already on the target path; registry values will be verified." }) -Data ([pscustomobject][ordered]@{
                    Label = $item.Label; SourcePath = $sourcePath; TargetPath = $targetPath; AlreadyOnTarget = $true; RegistryVerified = [bool]$Apply
                })
                continue
            }

            if (Test-DefenderReparsePoint -Path $sourcePath) {
                $existingTarget = Get-DefenderReparsePointTarget -Path $sourcePath
                $linkMatchesTarget = (Get-ComparableDefenderPath -Path $existingTarget) -eq $targetComparable
                if (-not $linkMatchesTarget) {
                    throw "$($item.Label) is a reparse point targeting $existingTarget, not the selected destination; it was left unchanged."
                }
                if (-not $Apply) {
                    $results += New-DefenderResult -Component 'UserDataMigration' -Status 'Preview' -Message "$($item.Label): already migrated to the selected destination; execution will update and verify registry paths." -Data ([pscustomobject][ordered]@{
                        Label = $item.Label; SourcePath = $sourcePath; TargetPath = $targetPath; AlreadyOnTarget = $true; RegistryVerified = $false
                    })
                    continue
                }
                Set-DefenderKnownFolderRegistryPath -Name $item.ShellName -Path $targetPath
                $oldLinkRemoved = $true
                try {
                    [System.IO.Directory]::Delete($sourcePath, $false)
                    Write-DefenderLog -Component 'UserDataMigration' -Message ('已清理旧目录联接：source={0} target={1}' -f $sourcePath, $targetPath)
                }
                catch {
                    $oldLinkRemoved = $false
                    Write-DefenderLog -Level WARN -Component 'UserDataMigration' -Message ('注册表已指向迁移目标，但旧目录联接清理失败：source={0} reason={1}' -f $sourcePath, $_.Exception.Message)
                }
                $results += New-DefenderResult -Component 'UserDataMigration' -Status $(if ($oldLinkRemoved) { 'Success' } else { 'Partial' }) -Message $(if ($oldLinkRemoved) { "$($item.Label): existing migrated data was verified and registered at the target path." } else { "$($item.Label): registry points to the verified target, but the old directory junction could not be removed." }) -Data ([pscustomobject][ordered]@{
                    Label = $item.Label; SourcePath = $sourcePath; TargetPath = $targetPath; AlreadyOnTarget = $true; RegistryVerified = $true; OldLinkRemoved = $oldLinkRemoved
                })
                continue
            }

            [Int64]$byteCount = 0
            try { $byteCount = [Int64](Get-DefenderDirectoryByteCount -Path $sourcePath) } catch { $byteCount = 0 }

            if (-not $Apply) {
                $results += New-DefenderResult -Component 'UserDataMigration' -Status 'Preview' -Message ("{0}: would move to {1} ({2} MB) and update the known-folder registry paths." -f $item.Label, $targetPath, [math]::Round($byteCount / 1MB, 1)) -Data ([pscustomobject][ordered]@{
                    Label = $item.Label; SourcePath = $sourcePath; TargetPath = $targetPath; ByteCount = $byteCount
                })
                continue
            }

            if (Test-Path -LiteralPath $targetPath) {
                throw "Destination already exists: $targetPath"
            }
            if (Test-DefenderTreeHasReparsePoint -RootPath $sourcePath) {
                throw 'Source folder contains a reparse point; it was left unchanged to avoid copying or deleting data outside the folder.'
            }
            [Int64]$requiredBytes = $byteCount + 268435456
            [Int64]$availableBytes = Get-DefenderAvailableBytes -Path $driveRoot
            if ($availableBytes -lt $requiredBytes) {
                throw ("Not enough free space on {0}. Required about {1} MB; available {2} MB." -f $driveRoot, [math]::Round($requiredBytes / 1MB, 1), [math]::Round($availableBytes / 1MB, 1))
            }

            Ensure-DefenderDirectory -Path $targetPath | Out-Null
            Write-DefenderLog -Component 'UserDataMigration' -Message ('开始 robocopy：source={0} target={1}' -f $sourcePath, $targetPath)
            $robocopyOutput = & robocopy.exe $sourcePath $targetPath /E /COPY:DAT /R:1 /W:1 /NJH /NJS /NP 2>&1
            $robocopyCode = $LASTEXITCODE
            Write-DefenderLog -Component 'UserDataMigration' -Message ('robocopy 结束：source={0} target={1} exit={2}' -f $sourcePath, $targetPath, $robocopyCode)
            foreach ($outputLine in $robocopyOutput) {
                if (-not [string]::IsNullOrWhiteSpace([string]$outputLine)) {
                    Write-DefenderLog -Component 'UserDataMigration' -Message ('robocopy 输出：{0}' -f ([string]$outputLine).TrimEnd())
                }
            }
            if ($robocopyCode -ge 8) {
                throw ("robocopy failed with exit code {0}: {1}" -f $robocopyCode, (@($robocopyOutput) | Select-Object -Last 3) -join ' ')
            }

            $sourceManifest = @(Get-DefenderFileManifest -RootPath $sourcePath)
            $targetManifest = @(Get-DefenderFileManifest -RootPath $targetPath)
            if (-not (Test-DefenderFileManifestMatch -Expected $sourceManifest -Actual $targetManifest)) {
                throw 'Copied file manifest does not match the source; the original folder was kept untouched.'
            }

            Set-DefenderKnownFolderRegistryPath -Name $item.ShellName -Path $targetPath
            try {
                Remove-Item -LiteralPath $sourcePath -Recurse -Force -ErrorAction Stop
                Write-DefenderLog -Component 'UserDataMigration' -Message ('注册表校验成功后清理原目录：{0}' -f $sourcePath)
            }
            catch {
                $results += New-DefenderResult -Component 'UserDataMigration' -Status 'Partial' -Message ("{0}: registry points to the verified target, but the original directory could not be removed: {1}" -f $item.Label, $_.Exception.Message) -Data ([pscustomobject][ordered]@{
                    Label = $item.Label; SourcePath = $sourcePath; TargetPath = $targetPath; ByteCount = $byteCount; FileCount = $sourceManifest.Count; RegistryVerified = $true; SourceRemoved = $false
                })
                continue
            }

            $results += New-DefenderResult -Component 'UserDataMigration' -Status 'Success' -Message ("{0}: moved to {1}; known-folder registry paths were verified." -f $item.Label, $targetPath) -Data ([pscustomobject][ordered]@{
                Label = $item.Label; SourcePath = $sourcePath; TargetPath = $targetPath; ByteCount = $byteCount; FileCount = $sourceManifest.Count; RegistryVerified = $true; SourceRemoved = $true
            })
        }
        catch {
            Write-DefenderLog -Level ERROR -Component 'UserDataMigration' -Message ('用户目录迁移失败：source={0} target={1} reason={2}' -f $sourcePath, $targetPath, $_.Exception.Message)
            $results += New-DefenderResult -Component 'UserDataMigration' -Status 'Failure' -Message ("{0}: {1}" -f $item.Label, $_.Exception.Message) -Data ([pscustomobject][ordered]@{
                Label = $item.Label; SourcePath = $sourcePath; TargetPath = $targetPath
            })
        }
    }

    return $results
}

Set-StrictMode -Version Latest

function Get-DefenderCleanupRoots {
    [CmdletBinding()]
    param(
        [string]$SystemDriveRoot = ($env:SystemDrive + '\')
    )

    $roots = @(
        [pscustomobject]@{ Category = 'UserTemp'; Path = $env:TEMP },
        [pscustomobject]@{ Category = 'WindowsTemp'; Path = (Join-Path $env:windir 'Temp') },
        [pscustomobject]@{ Category = 'WindowsErrorReporting'; Path = (Join-Path $env:ProgramData 'Microsoft\Windows\WER\ReportArchive') },
        [pscustomobject]@{ Category = 'WindowsErrorReporting'; Path = (Join-Path $env:ProgramData 'Microsoft\Windows\WER\ReportQueue') },
        [pscustomobject]@{ Category = 'WindowsErrorReporting'; Path = (Join-Path $env:LOCALAPPDATA 'Microsoft\Windows\WER\ReportArchive') },
        [pscustomobject]@{ Category = 'WindowsErrorReporting'; Path = (Join-Path $env:LOCALAPPDATA 'Microsoft\Windows\WER\ReportQueue') }
    )

    return @($roots | Where-Object {
        -not [string]::IsNullOrWhiteSpace($_.Path) -and
        (Test-Path -LiteralPath $_.Path -PathType Container) -and
        (Test-DefenderPathWithinRoot -Candidate $_.Path -Root $SystemDriveRoot)
    })
}

function Get-DefenderCleanupCandidates {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [string]$ConfigDirectory,
        [object[]]$CandidateRoots,
        [string]$SystemDriveRoot = ($env:SystemDrive + '\'),
        [datetime]$Now = (Get-Date)
    )

    $policy = Get-DefenderConfiguration -ToolRoot $ToolRoot -Name 'CleanupPolicy.json' -ConfigDirectory $ConfigDirectory
    $enabledCategories = @($policy.enabledCategories)
    $minimumAgeDays = [int]$policy.minimumAgeDays
    $cutoff = $Now.AddDays(-1 * $minimumAgeDays)
    $roots = if ($null -eq $CandidateRoots -or $CandidateRoots.Count -eq 0) { Get-DefenderCleanupRoots -SystemDriveRoot $SystemDriveRoot } else { $CandidateRoots }
    $candidates = @()

    foreach ($root in $roots) {
        if ($enabledCategories -notcontains $root.Category) {
            continue
        }
        if (-not (Test-Path -LiteralPath $root.Path -PathType Container)) {
            continue
        }
        if (-not (Test-DefenderPathWithinRoot -Candidate $root.Path -Root $SystemDriveRoot)) {
            continue
        }
        $resolvedRoot = Resolve-DefenderPath -Path $root.Path -RequireExisting
        $rootPrefix = (Get-ComparableDefenderPath -Path $resolvedRoot) + [System.IO.Path]::DirectorySeparatorChar
        foreach ($file in @(Get-DefenderSafeFiles -RootPath $resolvedRoot)) {
            Write-DefenderLog -Component 'CleanupAudit' -Message ('检查清理文件：{0}' -f $file.FullName)
            if ($file.LastWriteTime -gt $cutoff) {
                Write-DefenderLog -Component 'CleanupAudit' -Message ('保留近期文件：{0}' -f $file.FullName)
                continue
            }
            $relativePath = $file.FullName.Substring($rootPrefix.Length)
            $candidates += [pscustomobject][ordered]@{
                Category      = $root.Category
                RootPath      = $resolvedRoot
                Path          = $file.FullName
                RelativePath  = $relativePath
                Length        = [Int64]$file.Length
                LastWriteTime = $file.LastWriteTime
            }
            Write-DefenderLog -Component 'CleanupAudit' -Message ('列入清理候选：{0} bytes={1}' -f $file.FullName, $file.Length)
        }
    }

    return $candidates
}

function Get-DefenderCleanupSummary {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][object[]]$Candidates)

    $groups = @()
    foreach ($group in @($Candidates | Group-Object Category)) {
        [Int64]$bytes = 0
        foreach ($candidate in @($group.Group)) {
            $bytes += [Int64]$candidate.Length
        }
        $groups += [pscustomobject][ordered]@{
            Category  = $group.Name
            FileCount = $group.Count
            ByteCount = $bytes
        }
    }
    return $groups
}

function Test-DefenderCleanupReadiness {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [string]$ConfigDirectory
    )

    $audit = Get-DefenderMigrationAudit -ToolRoot $ToolRoot -ConfigDirectory $ConfigDirectory
    return [pscustomobject][ordered]@{
        Ready                       = $audit.ReadyForCleanup
        PendingPortableCandidates   = $audit.PendingPortableCandidatesCount
        UnacknowledgedInstalledApps = $audit.UnacknowledgedInstalledCount
    }
}

function Get-DefenderCleanupQuarantinePath {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][string]$RunId,
        [Parameter(Mandatory = $true)][object]$Candidate
    )

    $categoryRoot = Ensure-DefenderDirectory -Path (Join-Path $ToolRoot (Join-Path 'runtimes\quarantine\cleanup' (Join-Path $RunId $Candidate.Category)))
    $rootLabel = (ConvertTo-DefenderSafeName -Name $Candidate.RootPath)
    $destinationRoot = Ensure-DefenderDirectory -Path (Join-Path $categoryRoot $rootLabel)
    $destinationPath = Join-Path $destinationRoot $Candidate.RelativePath
    if (-not (Test-DefenderPathWithinRoot -Candidate $destinationPath -Root $destinationRoot)) {
        throw 'Cleanup destination escapes its quarantine root.'
    }
    return $destinationPath
}

function Invoke-DefenderSafeCleanup {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][string]$RunId,
        [Parameter(Mandatory = $true)][object[]]$Candidates,
        [switch]$EmptyRecycleBin
    )

    [Int64]$movedBytes = 0
    $movedCount = 0
    $skipped = @()
    foreach ($candidate in $Candidates) {
        try {
            Write-DefenderLog -Component 'Cleanup' -Message ('开始隔离文件：source={0}' -f $candidate.Path)
            if (-not (Test-Path -LiteralPath $candidate.Path -PathType Leaf)) {
                throw 'File no longer exists.'
            }
            if (-not (Test-DefenderPathWithinRoot -Candidate $candidate.Path -Root ($env:SystemDrive + '\'))) {
                throw 'Cleanup source is not located on the system drive.'
            }
            $destinationPath = Get-DefenderCleanupQuarantinePath -ToolRoot $ToolRoot -RunId $RunId -Candidate $candidate
            Ensure-DefenderDirectory -Path (Split-Path -Parent $destinationPath) | Out-Null
            Move-Item -LiteralPath $candidate.Path -Destination $destinationPath -ErrorAction Stop
            Write-DefenderLog -Component 'Cleanup' -Message ('文件已移动：source={0} destination={1}' -f $candidate.Path, $destinationPath)
            if (-not (Test-Path -LiteralPath $destinationPath -PathType Leaf)) {
                throw 'Quarantine destination could not be verified.'
            }
            $movedCount++
            $movedBytes += [Int64]$candidate.Length
        }
        catch {
            Write-DefenderLog -Level ERROR -Component 'Cleanup' -Message ('文件隔离失败：path={0} reason={1}' -f $candidate.Path, $_.Exception.Message)
            $skipped += [pscustomobject][ordered]@{
                Path   = $candidate.Path
                Reason = $_.Exception.Message
            }
        }
    }

    $recycleBinStatus = 'NotRequested'
    if ($EmptyRecycleBin) {
        try {
            Write-DefenderLog -Component 'Cleanup' -Message '开始清空回收站。'
            Clear-RecycleBin -Force -ErrorAction Stop
            $recycleBinStatus = 'Emptied'
            Write-DefenderLog -Component 'Cleanup' -Message '回收站清空完成。'
        }
        catch {
            $recycleBinStatus = 'Failed: ' + $_.Exception.Message
            Write-DefenderLog -Level ERROR -Component 'Cleanup' -Message ('清空回收站失败：{0}' -f $_.Exception.Message)
        }
    }

    $status = if ($skipped.Count -eq 0 -and -not ($recycleBinStatus -like 'Failed:*')) { 'Success' } elseif ($movedCount -gt 0) { 'Partial' } else { 'Failure' }
    return New-DefenderResult -Component 'Cleanup' -Status $status -Message 'Cleanup moved only approved stale files to quarantine.' -Data ([pscustomobject][ordered]@{
        MovedFileCount = $movedCount
        MovedByteCount = $movedBytes
        Skipped        = $skipped
        RecycleBin     = $recycleBinStatus
    })
}

Set-StrictMode -Version Latest

$script:Win11MoSetupKeyPath = 'SYSTEM\Setup\MoSetup'
$script:Win11MoSetupKeyName = 'HKLM\SYSTEM\Setup\MoSetup'
$script:Win11TpmBypassValueName = 'AllowUpgradesWithUnsupportedTPMOrCPU'

function Get-DefenderWin11TpmBypassState {
    $registryView = if ([Environment]::Is64BitOperatingSystem) { [Microsoft.Win32.RegistryView]::Registry64 } else { [Microsoft.Win32.RegistryView]::Registry32 }
    $baseKey = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::LocalMachine, $registryView)
    try {
        $key = $baseKey.OpenSubKey($script:Win11MoSetupKeyPath, $false)
        if ($null -eq $key) {
            return [pscustomobject]@{ KeyExists = $false; ValueExists = $false; ValueKind = $null; Value = $null }
        }
        try {
            $valueExists = @($key.GetValueNames()) -contains $script:Win11TpmBypassValueName
            if (-not $valueExists) {
                return [pscustomobject]@{ KeyExists = $true; ValueExists = $false; ValueKind = $null; Value = $null }
            }
            $kind = $key.GetValueKind($script:Win11TpmBypassValueName)
            $value = $key.GetValue($script:Win11TpmBypassValueName, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
            return [pscustomobject]@{ KeyExists = $true; ValueExists = $true; ValueKind = [string]$kind; Value = $value }
        }
        finally { $key.Dispose() }
    }
    finally { $baseKey.Dispose() }
}

function Invoke-DefenderRegistryCommand {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string[]]$Arguments)

    $regDirectory = Join-Path $env:SystemRoot 'System32'
    if ([Environment]::Is64BitOperatingSystem -and -not [Environment]::Is64BitProcess) {
        $regDirectory = Join-Path $env:SystemRoot 'Sysnative'
    }
    $regPath = Join-Path $regDirectory 'reg.exe'
    if (-not (Test-Path -LiteralPath $regPath -PathType Leaf)) { throw "reg.exe was not found: $regPath" }
    Write-DefenderLog -Component 'Win11UpgradeCompatibility' -Message ("执行注册表命令：reg.exe {0}" -f ($Arguments -join ' '))
    $output = @(& $regPath @Arguments 2>&1)
    $exitCode = $LASTEXITCODE
    foreach ($line in $output) {
        Write-DefenderLog -Component 'Win11UpgradeCompatibility' -Message ([string]$line)
    }
    if ($exitCode -ne 0) { throw "reg.exe exited with code $exitCode." }
}

function Restore-DefenderWin11TpmBypassFromJournal {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][object]$Journal)

    $state = Get-DefenderWin11TpmBypassState
    if (-not $state.ValueExists -or $state.ValueKind -ne 'DWord' -or [int]$state.Value -ne 1) {
        throw 'The TPM compatibility registry value changed after AntiDefender set it; refusing to overwrite the external change.'
    }

    if ([bool]$Journal.OriginalValueExists) {
        if ([string]$Journal.OriginalValueKind -ne 'DWord') { throw 'The recorded original registry value type is unsupported.' }
        Invoke-DefenderRegistryCommand -Arguments @('add', $script:Win11MoSetupKeyName, '/v', $script:Win11TpmBypassValueName, '/t', 'REG_DWORD', '/d', ([string][int]$Journal.OriginalValue), '/f')
    }
    else {
        Invoke-DefenderRegistryCommand -Arguments @('delete', $script:Win11MoSetupKeyName, '/v', $script:Win11TpmBypassValueName, '/f')
    }

    $restored = Get-DefenderWin11TpmBypassState
    if ([bool]$Journal.OriginalValueExists) {
        if (-not $restored.ValueExists -or $restored.ValueKind -ne 'DWord' -or [int]$restored.Value -ne [int]$Journal.OriginalValue) {
            throw 'Restored TPM compatibility registry value does not match the recorded original value.'
        }
    }
    elseif ($restored.ValueExists) {
        throw 'The TPM compatibility registry value still exists after restore.'
    }

    if (-not [bool]$Journal.OriginalKeyExists -and $restored.KeyExists) {
        $registryView = if ([Environment]::Is64BitOperatingSystem) { [Microsoft.Win32.RegistryView]::Registry64 } else { [Microsoft.Win32.RegistryView]::Registry32 }
        $baseKey = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::LocalMachine, $registryView)
        try {
            $key = $baseKey.OpenSubKey($script:Win11MoSetupKeyPath, $false)
            if ($null -ne $key) {
                try { $empty = @($key.GetValueNames()).Count -eq 0 -and @($key.GetSubKeyNames()).Count -eq 0 }
                finally { $key.Dispose() }
                if ($empty) { Invoke-DefenderRegistryCommand -Arguments @('delete', $script:Win11MoSetupKeyName, '/f') }
            }
        }
        finally { $baseKey.Dispose() }
    }
}

function Get-DefenderWin11UpgradePolicy {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [string]$ConfigDirectory
    )

    $configuration = Get-DefenderConfiguration -ToolRoot $ToolRoot -Name 'Win11UpgradeCompatibility.json' -ConfigDirectory $ConfigDirectory
    $requiredNames = @('enabled', 'defaultWaitTimeoutSeconds', 'minimumWaitTimeoutSeconds', 'maximumWaitTimeoutSeconds', 'pollIntervalSeconds')
    foreach ($requiredName in $requiredNames) {
        if ($null -eq $configuration.PSObject.Properties[$requiredName]) {
            throw "Windows 11 compatibility configuration is missing: $requiredName"
        }
    }

    $policy = [pscustomobject][ordered]@{
        Enabled          = [bool]$configuration.enabled
        DefaultTimeout   = [int]$configuration.defaultWaitTimeoutSeconds
        MinimumTimeout   = [int]$configuration.minimumWaitTimeoutSeconds
        MaximumTimeout   = [int]$configuration.maximumWaitTimeoutSeconds
        PollInterval     = [int]$configuration.pollIntervalSeconds
    }
    if ($policy.MinimumTimeout -lt 1 -or $policy.MaximumTimeout -lt $policy.MinimumTimeout -or
        $policy.DefaultTimeout -lt $policy.MinimumTimeout -or $policy.DefaultTimeout -gt $policy.MaximumTimeout -or
        $policy.PollInterval -lt 1) {
        throw 'Windows 11 compatibility configuration contains an invalid timeout range.'
    }
    return $policy
}

function Get-DefenderWin11UpgradeTargetPath {
    [CmdletBinding()]
    param(
        [string]$TestTargetPath,
        [switch]$UseTestTarget
    )

    if ($UseTestTarget) {
        return (Resolve-DefenderPath -Path $TestTargetPath)
    }
    return (Resolve-DefenderPath -Path 'C:\$WINDOWS.~BT\Sources\AppraiserRes.dll')
}

function Test-DefenderWin11UpgradeTarget {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$TargetPath)

    $resolvedTargetPath = Resolve-DefenderPath -Path $TargetPath
    $targetDirectory = Split-Path -Parent $resolvedTargetPath
    if (-not (Test-Path -LiteralPath $targetDirectory -PathType Container)) {
        return [pscustomobject][ordered]@{
            Exists       = $false
            IsValidFile  = $false
            Reason       = 'Upgrade source directory has not appeared.'
            TargetPath   = $resolvedTargetPath
        }
    }
    if (-not (Test-Path -LiteralPath $resolvedTargetPath)) {
        return [pscustomobject][ordered]@{
            Exists       = $false
            IsValidFile  = $false
            Reason       = 'Upgrade target file has not appeared.'
            TargetPath   = $resolvedTargetPath
        }
    }

    $targetItem = Get-Item -LiteralPath $resolvedTargetPath -Force -ErrorAction Stop
    if ($targetItem.PSIsContainer) {
        return [pscustomobject][ordered]@{
            Exists       = $true
            IsValidFile  = $false
            Reason       = 'Upgrade target is a directory.'
            TargetPath   = $resolvedTargetPath
        }
    }
    if (Test-DefenderReparsePoint -Path $resolvedTargetPath) {
        return [pscustomobject][ordered]@{
            Exists       = $true
            IsValidFile  = $false
            Reason       = 'Upgrade target is a reparse point.'
            TargetPath   = $resolvedTargetPath
        }
    }

    return [pscustomobject][ordered]@{
        Exists       = $true
        IsValidFile  = $true
        Reason       = 'Upgrade target file is available.'
        TargetPath   = $resolvedTargetPath
        Length       = [Int64]$targetItem.Length
        IsReadOnly   = [bool]$targetItem.IsReadOnly
        Attributes   = [int]$targetItem.Attributes
    }
}

function Wait-DefenderWin11UpgradeTarget {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$TargetPath,
        [Parameter(Mandatory = $true)][int]$TimeoutSeconds,
        [Parameter(Mandatory = $true)][int]$PollIntervalSeconds
    )

    $stopwatch = [Diagnostics.Stopwatch]::StartNew()
    do {
        $state = Test-DefenderWin11UpgradeTarget -TargetPath $TargetPath
        if ($state.IsValidFile) {
            return [pscustomobject][ordered]@{
                Found          = $true
                ElapsedSeconds = [int][Math]::Floor($stopwatch.Elapsed.TotalSeconds)
                State          = $state
            }
        }
        if ($TimeoutSeconds -le 0 -or $stopwatch.Elapsed.TotalSeconds -ge $TimeoutSeconds) {
            break
        }
        Start-Sleep -Seconds $PollIntervalSeconds
    } while ($true)

    return [pscustomobject][ordered]@{
        Found          = $false
        ElapsedSeconds = [int][Math]::Floor($stopwatch.Elapsed.TotalSeconds)
        State          = $state
    }
}

function Get-DefenderWin11UpgradeRunRoot {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][string]$RunId
    )

    if ($RunId -notmatch '^[A-Za-z0-9-]+$') {
        throw 'Run ID contains invalid characters.'
    }
    $runRoot = Join-Path $ToolRoot (Join-Path 'runtimes\quarantine\win11Update' $RunId)
    if (Test-Path -LiteralPath $runRoot) {
        throw "Windows 11 compatibility run directory already exists: $runRoot"
    }
    return (Ensure-DefenderDirectory -Path $runRoot)
}

function Save-DefenderWin11UpgradeJournal {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$RunRoot,
        [Parameter(Mandatory = $true)][object]$Journal
    )

    $journalPath = Join-Path $RunRoot 'Operation.json'
    if (Test-Path -LiteralPath $journalPath) {
        throw "Windows 11 compatibility journal already exists: $journalPath"
    }
    $json = $Journal | ConvertTo-Json -Depth 8
    [System.IO.File]::WriteAllText($journalPath, $json, [Text.Encoding]::UTF8)
    (Get-Item -LiteralPath $journalPath -Force).IsReadOnly = $true
    return $journalPath
}

function Get-DefenderWin11UpgradeJournal {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][string]$RunId
    )

    if ($RunId -notmatch '^[A-Za-z0-9-]+$') {
        throw 'Run ID contains invalid characters.'
    }
    $journalPath = Join-Path $ToolRoot (Join-Path 'runtimes\quarantine\win11Update' (Join-Path $RunId 'Operation.json'))
    if (-not (Test-Path -LiteralPath $journalPath -PathType Leaf)) {
        throw "Windows 11 compatibility journal was not found: $RunId"
    }
    if (Test-DefenderReparsePoint -Path $journalPath) {
        throw 'Windows 11 compatibility journal is a reparse point.'
    }
    return (Get-Content -LiteralPath $journalPath -Raw -Encoding UTF8 | ConvertFrom-Json)
}

function Get-DefenderWin11UpgradePreflight {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [string]$ConfigDirectory,
        [string]$TestTargetPath,
        [switch]$UseTestTarget
    )

    $state = Get-DefenderWin11TpmBypassState
    return New-DefenderResult -Component 'Win11UpgradeCompatibilityPreflight' -Status 'Preview' -Message 'Windows 11 compatibility registry preflight completed without modifying the system.' -Data ([pscustomobject][ordered]@{
        IsAdministrator = Test-DefenderAdministrator
        RegistryPath    = $script:Win11MoSetupKeyName
        ValueName       = $script:Win11TpmBypassValueName
        KeyExists       = $state.KeyExists
        ValueExists     = $state.ValueExists
        ValueKind       = $state.ValueKind
        Value           = $state.Value
    })
}

function Restore-DefenderWin11UpgradeFromBackup {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$TargetPath,
        [Parameter(Mandatory = $true)][string]$BackupPath,
        [Parameter(Mandatory = $true)][bool]$OriginalReadOnly,
        [Parameter(Mandatory = $true)][string]$OriginalHash
    )

    if (-not (Test-Path -LiteralPath $BackupPath -PathType Leaf) -or (Test-DefenderReparsePoint -Path $BackupPath)) {
        throw 'Verified backup file is unavailable for restoration.'
    }
    $backupHash = (Get-FileHash -LiteralPath $BackupPath -Algorithm SHA256).Hash
    if ($backupHash -ne $OriginalHash) {
        throw 'Backup hash does not match the recorded original file.'
    }

    if (Test-Path -LiteralPath $TargetPath) {
        $targetItem = Get-Item -LiteralPath $TargetPath -Force -ErrorAction Stop
        if ($targetItem.PSIsContainer -or (Test-DefenderReparsePoint -Path $TargetPath)) {
            throw 'Target is not a regular file and cannot be restored.'
        }
        $targetItem.IsReadOnly = $false
    }
    Write-DefenderLog -Component 'Win11UpgradeRevert' -Message ('开始从备份恢复文件：backup={0} target={1}' -f $BackupPath, $TargetPath)
    Copy-Item -LiteralPath $BackupPath -Destination $TargetPath -Force -ErrorAction Stop
    $restoredItem = Get-Item -LiteralPath $TargetPath -Force -ErrorAction Stop
    $restoredItem.IsReadOnly = $OriginalReadOnly
    $restoredHash = (Get-FileHash -LiteralPath $TargetPath -Algorithm SHA256).Hash
    if ($restoredHash -ne $OriginalHash) {
        throw 'Restored target hash does not match the original file.'
    }
    Write-DefenderLog -Component 'Win11UpgradeRevert' -Message ('备份恢复并校验完成：target={0}' -f $TargetPath)
}

function Invoke-DefenderWin11UpgradeCompatibility {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][string]$RunId
    )

    $runRoot = $null
    $journalPath = $null
    $journal = $null
    $registryWriteAttempted = $false
    try {
        $runRoot = Get-DefenderWin11UpgradeRunRoot -ToolRoot $ToolRoot -RunId $RunId
        $original = Get-DefenderWin11TpmBypassState
        if ($original.ValueExists -and $original.ValueKind -ne 'DWord') {
            throw "Existing registry value has unsupported type '$($original.ValueKind)'; no value was changed."
        }
        $journal = [pscustomobject][ordered]@{
            OperationType       = 'MoSetupTpmBypass'
            RunId               = $RunId
            RegistryPath        = $script:Win11MoSetupKeyName
            ValueName           = $script:Win11TpmBypassValueName
            OriginalKeyExists   = [bool]$original.KeyExists
            OriginalValueExists = [bool]$original.ValueExists
            OriginalValueKind   = $original.ValueKind
            OriginalValue       = if ($original.ValueExists) { [int]$original.Value } else { $null }
            AppliedValue        = 1
            CreatedAt           = (Get-Date).ToString('o')
        }
        $journalPath = Save-DefenderWin11UpgradeJournal -RunRoot $runRoot -Journal $journal
        Write-DefenderLog -Component 'Win11UpgradeCompatibility' -Message ('已保存兼容设置回退记录：{0}' -f $journalPath)

        $registryWriteAttempted = $true
        Invoke-DefenderRegistryCommand -Arguments @('add', $script:Win11MoSetupKeyName, '/v', $script:Win11TpmBypassValueName, '/t', 'REG_DWORD', '/d', '1', '/f')
        $applied = Get-DefenderWin11TpmBypassState
        if (-not $applied.ValueExists -or $applied.ValueKind -ne 'DWord' -or [int]$applied.Value -ne 1) {
            throw 'Windows 11 compatibility registry value verification failed.'
        }
        Write-DefenderLog -Component 'Win11UpgradeCompatibility' -Message ('注册表兼容项回读验证通过：path={0} name={1} value=1' -f $script:Win11MoSetupKeyName, $script:Win11TpmBypassValueName)

        try {
            Start-Process -FilePath 'ms-settings:windowsupdate' -ErrorAction Stop | Out-Null
            Write-DefenderLog -Component 'Win11UpgradeCompatibility' -Message '已打开 Windows Update 页面；请在页面中检查并启动 Windows 11 升级。'
        }
        catch {
            Write-DefenderLog -Level WARN -Component 'Win11UpgradeCompatibility' -Message ('注册表设置已生效，但无法打开 Windows Update 页面：{0}' -f $_.Exception.Message)
            return New-DefenderResult -Component 'Win11UpgradeCompatibility' -Status 'Partial' -Message 'Compatibility registry value was set, but the Windows Update page could not be opened.' -Data ([pscustomobject]@{ RunId = $RunId; JournalPath = $journalPath; RegistryValue = 1 })
        }

        return New-DefenderResult -Component 'Win11UpgradeCompatibility' -Status 'Success' -Message 'Windows 11 compatibility registry value was set and verified; Windows Update was opened.' -Data ([pscustomobject][ordered]@{
            RunId = $RunId
            RegistryPath = $script:Win11MoSetupKeyName
            ValueName = $script:Win11TpmBypassValueName
            Value = 1
            JournalPath = $journalPath
        })
    }
    catch {
        Write-DefenderLog -Level ERROR -Component 'Win11UpgradeCompatibility' -Message ('兼容注册表设置失败：reason={0}' -f $_.Exception.Message)
        $restoreStatus = 'NotRequired'
        if ($registryWriteAttempted -and $null -ne $journal) {
            try {
                Restore-DefenderWin11TpmBypassFromJournal -Journal $journal
                $restoreStatus = 'RestoredOriginalRegistryState'
            }
            catch {
                $restoreStatus = 'RestoreFailed: ' + $_.Exception.Message
                Write-DefenderLog -Level ERROR -Component 'Win11UpgradeCompatibility' -Message ('注册表自动回滚失败：{0}' -f $_.Exception.Message)
            }
        }
        return New-DefenderResult -Component 'Win11UpgradeCompatibility' -Status 'Failure' -Message $_.Exception.Message -Data ([pscustomobject][ordered]@{
            RunId = $RunId
            JournalPath = $journalPath
            RestoreStatus = $restoreStatus
        })
    }
}
function Invoke-DefenderWin11UpgradeRevert {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][string]$RunId,
        [switch]$UseTestTarget
    )

    try {
        $journal = Get-DefenderWin11UpgradeJournal -ToolRoot $ToolRoot -RunId $RunId
        if ($null -ne $journal.PSObject.Properties['OperationType'] -and $journal.OperationType -eq 'MoSetupTpmBypass') {
            if ($journal.RegistryPath -cne $script:Win11MoSetupKeyName -or $journal.ValueName -cne $script:Win11TpmBypassValueName) {
                throw 'Journal registry target does not match the allowed Windows upgrade compatibility value.'
            }
            Restore-DefenderWin11TpmBypassFromJournal -Journal $journal
            Write-DefenderLog -Component 'Win11UpgradeRevert' -Message ('已恢复原注册表状态：path={0} name={1}' -f $journal.RegistryPath, $journal.ValueName)
            return New-DefenderResult -Component 'Win11UpgradeCompatibilityRevert' -Status 'Success' -Message 'Original Windows 11 compatibility registry state was restored.' -Data ([pscustomobject]@{
                RunId = $RunId
                RegistryPath = $journal.RegistryPath
                ValueName = $journal.ValueName
                OriginalValueExists = [bool]$journal.OriginalValueExists
                OriginalValue = $journal.OriginalValue
            })
        }
        $expectedTargetPath = Get-DefenderWin11UpgradeTargetPath -TestTargetPath $journal.TargetPath -UseTestTarget:$UseTestTarget
        if ((Get-ComparableDefenderPath -Path $journal.TargetPath) -cne (Get-ComparableDefenderPath -Path $expectedTargetPath)) {
            throw 'Journal target does not match the allowed Windows upgrade target.'
        }
        $targetState = Test-DefenderWin11UpgradeTarget -TargetPath $journal.TargetPath
        if (-not $targetState.IsValidFile -or $targetState.Length -ne 0) {
            throw 'Current target was changed outside this tool and will not be overwritten.'
        }
        Restore-DefenderWin11UpgradeFromBackup -TargetPath $journal.TargetPath -BackupPath $journal.BackupPath -OriginalReadOnly ([bool]$journal.OriginalReadOnly) -OriginalHash $journal.OriginalHash
        return New-DefenderResult -Component 'Win11UpgradeCompatibilityRevert' -Status 'Success' -Message 'Original Windows upgrade compatibility file was restored from the verified backup.' -Data ([pscustomobject][ordered]@{
            RunId      = $RunId
            TargetPath = $journal.TargetPath
            BackupPath = $journal.BackupPath
        })
    }
    catch {
        return New-DefenderResult -Component 'Win11UpgradeCompatibilityRevert' -Status 'Failure' -Message $_.Exception.Message -Data ([pscustomobject]@{ RunId = $RunId })
    }
}

Set-StrictMode -Version Latest

function Confirm-DefenderProcessRemediation {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][object[]]$Candidates,
        [Parameter(Mandatory = $true)][object[]]$References,
        [Parameter(Mandatory = $true)][object]$DirectoryPreview,
        [Parameter(Mandatory = $true)][string]$ManifestPath,
        [Parameter(Mandatory = $true)][string]$ToolRoot
    )

    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -AssemblyName System.Drawing

    $candidateLines = @($Candidates | ForEach-Object {
        ("PID {0}  {1}  CPU {2}%  私有内存 {3:N0} MB  签名 {4}`n{5}" -f $_.ProcessId, $_.Name, $_.CpuPercent, ($_.PrivateBytes / 1MB), $_.SignatureStatus, $_.ImagePath)
    }) -join "`n`n"
    $referenceLines = if ($References.Count -eq 0) { '无精确匹配的自启动/服务/计划任务引用。' } else {
        @($References | ForEach-Object {
            $note = if ($_.Kind -eq 'ScheduledTask' -and -not $_.AllActionsMatch) { '（含其他动作，仅报告不删除）' } else { '（确认后尝试移除）' }
            '{0}: {1} ({2}) {3}' -f $_.Kind, $_.Location, $_.Name, $note
        }) -join "`n"
    }
    $previewText = @(
        '检测到签名未签名或校验失败的高资源进程。',
        '',
        $candidateLines,
        '',
        ('将移除的精确引用：' + "`n" + $referenceLines),
        '',
        ('将递归删除整个直接父目录（包括其他文件和子目录）：' + "`n" + $DirectoryPreview.ParentDirectory),
        ('目录项目：{0} 个文件、{1} 个目录；总大小 {2:N0} 字节。' -f $DirectoryPreview.FileCount, $DirectoryPreview.DirectoryCount, $DirectoryPreview.TotalBytes),
        ('完整目录项目清单：' + $ManifestPath),
        '',
        '选择“是”后将先复核并结束以上进程，再移除精确匹配的自启动/服务/任务引用，最后普通删除该目录。普通删除不能保证文件内容不可恢复。',
        '“否”跳过此目录组；“取消”同时停止后续目录组。'
    ) -join "`n"

    try {
        if (-not ('AntiDefender.UI.AntiDefenderMaterialDialog' -as [type])) {
            $assemblyPath = Join-Path $ToolRoot 'runtimes\materialSkin\MaterialSkin.dll'
            $sourcePaths = @('AntiDefenderTheme.cs', 'AntiDefenderMaterialForm.cs', 'AntiDefenderMaterialDialog.cs') |
                ForEach-Object { Join-Path $ToolRoot (Join-Path 'scripts\native' $_) }
            $assembly = [Reflection.Assembly]::LoadFrom($assemblyPath)
            $references = @($assemblyPath, [System.Windows.Forms.Form].Assembly.Location, [System.Drawing.Font].Assembly.Location)
            Add-Type -Path $sourcePaths -ReferencedAssemblies $references -ErrorAction Stop
        }
        $brandIconPath = Join-Path $ToolRoot 'assets\AntiDefenderIcon.ico'
        if (Test-Path -LiteralPath $brandIconPath -PathType Leaf) {
            [AntiDefender.UI.AntiDefenderMaterialForm]::BrandIconPath = $brandIconPath
        }
        $choice = [AntiDefender.UI.AntiDefenderMaterialDialog]::ShowMessage(
            $null, '异常应用检查 - 确认处置', $previewText, 'Warning', 'YesNoCancel')
    }
    catch {
        Write-Warning ("主题确认弹窗加载失败，改用系统弹窗：{0}" -f $_.Exception.Message)
        $choice = [System.Windows.Forms.MessageBox]::Show(
            $previewText,
            '异常应用检查 - 确认处置',
            [System.Windows.Forms.MessageBoxButtons]::YesNoCancel,
            [System.Windows.Forms.MessageBoxIcon]::Warning,
            [System.Windows.Forms.MessageBoxDefaultButton]::Button2
        )
    }
    if ($choice -eq [System.Windows.Forms.DialogResult]::Yes) { return 'Yes' }
    if ($choice -eq [System.Windows.Forms.DialogResult]::Cancel) { return 'Cancel' }
    return 'No'
}

Set-StrictMode -Version Latest
$script:ExceptionCheckCancelFile = $null
$script:ExceptionCheckCancelled = $false

function Test-DefenderExceptionCheckCancellation {
    [CmdletBinding()]
    param()
    if (-not [string]::IsNullOrWhiteSpace($script:ExceptionCheckCancelFile) -and (Test-Path -LiteralPath $script:ExceptionCheckCancelFile -PathType Leaf)) {
        $script:ExceptionCheckCancelled = $true
    }
    return [bool]$script:ExceptionCheckCancelled
}

function Get-DefenderProcessSnapshot {
    [CmdletBinding()]
    param()

    $cimById = @{}
    try {
        foreach ($item in @(Get-CimInstance -ClassName Win32_Process -ErrorAction Stop)) {
            $cimById[[int]$item.ProcessId] = $item
        }
    }
    catch {
        Write-DefenderLog -Level WARN -Component 'ExceptionCheck' -Message ('无法读取父进程信息：{0}' -f $_.Exception.Message)
    }

    $snapshot = @()
    $captureTimestamp = [Diagnostics.Stopwatch]::GetTimestamp()
    foreach ($process in @(Get-Process -ErrorAction SilentlyContinue)) {
        $startTime = $null
        $imagePath = ''
        $cpuSeconds = $null
        $privateBytes = $null
        try { $startTime = $process.StartTime.ToUniversalTime().Ticks } catch { }
        try { $imagePath = [string]$process.Path } catch { }
        try { $cpuSeconds = [double]$process.CPU } catch { }
        try { $privateBytes = [int64]$process.PrivateMemorySize64 } catch { }
        $parentId = $null
        if ($cimById.ContainsKey([int]$process.Id)) {
            try { $parentId = [int]$cimById[[int]$process.Id].ParentProcessId } catch { }
        }
        $snapshot += [pscustomobject][ordered]@{
            ProcessId = [int]$process.Id
            Name = [string]$process.ProcessName
            StartTimeTicks = $startTime
            ImagePath = $imagePath
            ParentProcessId = $parentId
            CpuSeconds = $cpuSeconds
            PrivateBytes = $privateBytes
            CaptureTimestamp = $captureTimestamp
            IdentityReadable = ($null -ne $startTime -and -not [string]::IsNullOrWhiteSpace($imagePath))
        }
    }
    return $snapshot
}

function Get-DefenderHighResourceCandidates {
    [CmdletBinding()]
    param(
        [int]$CpuSampleSeconds = 15,
        [double]$CpuThresholdPercent = 40,
        [double]$PrivateMemoryThresholdPercent = 20
    )

    $before = @(Get-DefenderProcessSnapshot)
    for ($second = 0; $second -lt $CpuSampleSeconds; $second++) {
        if (Test-DefenderExceptionCheckCancellation) { return @() }
        Start-Sleep -Seconds 1
    }
    if (Test-DefenderExceptionCheckCancellation) { return @() }
    $after = @(Get-DefenderProcessSnapshot)
    $afterById = @{}
    foreach ($process in $after) { $afterById[$process.ProcessId] = $process }
    $logicalCpuCount = [math]::Max(1, [Environment]::ProcessorCount)
    $physicalMemory = [int64](Get-CimInstance -ClassName Win32_ComputerSystem -ErrorAction Stop).TotalPhysicalMemory
    $memoryThreshold = [int64]($physicalMemory * ($PrivateMemoryThresholdPercent / 100.0))
    $candidates = @()

    foreach ($initial in $before) {
        if (-not $initial.IdentityReadable -or -not $afterById.ContainsKey($initial.ProcessId)) { continue }
        $current = $afterById[$initial.ProcessId]
        if (-not $current.IdentityReadable -or $initial.StartTimeTicks -ne $current.StartTimeTicks -or
            -not [string]::Equals($initial.ImagePath, $current.ImagePath, [StringComparison]::OrdinalIgnoreCase) -or
            ($null -eq $current.CpuSeconds -and $null -eq $current.PrivateBytes)) { continue }
        $cpuPercent = 0.0
        $elapsedSeconds = ($current.CaptureTimestamp - $initial.CaptureTimestamp) / [Diagnostics.Stopwatch]::Frequency
        if ($null -ne $initial.CpuSeconds -and $null -ne $current.CpuSeconds -and $elapsedSeconds -gt 0) {
            $cpuPercent = [math]::Max(0, (($current.CpuSeconds - $initial.CpuSeconds) / $elapsedSeconds / $logicalCpuCount) * 100.0)
        }
        $memoryEligible = ($null -ne $current.PrivateBytes -and $current.PrivateBytes -ge $memoryThreshold)
        if ($cpuPercent -lt $CpuThresholdPercent -and -not $memoryEligible) { continue }
        $signature = Get-DefenderProcessAuthenticodeState -ImagePath $current.ImagePath
        $candidates += [pscustomobject][ordered]@{
            ProcessId = $current.ProcessId
            Name = $current.Name
            StartTimeTicks = $current.StartTimeTicks
            ImagePath = $current.ImagePath
            ParentProcessId = $current.ParentProcessId
            CpuPercent = [math]::Round($cpuPercent, 2)
            PrivateBytes = $current.PrivateBytes
            SignatureStatus = $signature.Status
            SignatureMessage = $signature.Message
            FileHash = $signature.FileHash
            CandidateEligible = ($signature.Status -in @('NotSigned', 'HashMismatch', 'NotTrusted'))
            IdentityReadable = $true
        }
    }
    return $candidates
}

function Start-DefenderHighResourceCandidateScan {
    [CmdletBinding()]
    param(
        [string]$CancelFile,
        [ValidateRange(1, 120)][int]$CpuSampleSeconds = 15,
        [ValidateRange(1, 100)][double]$CpuThresholdPercent = 40,
        [ValidateRange(1, 100)][double]$PrivateMemoryThresholdPercent = 20
    )

    $script:ExceptionCheckCancelFile = $CancelFile
    $script:ExceptionCheckCancelled = $false
    Write-DefenderLog -Component 'ExceptionCheck' -Message ('开始采样进程：CPU {0}% / {1} 秒或私有内存 {2}% 触发签名检查。' -f $CpuThresholdPercent, $CpuSampleSeconds, $PrivateMemoryThresholdPercent)
    return @(Get-DefenderHighResourceCandidates -CpuSampleSeconds $CpuSampleSeconds -CpuThresholdPercent $CpuThresholdPercent -PrivateMemoryThresholdPercent $PrivateMemoryThresholdPercent)
}

function Get-DefenderProcessAuthenticodeState {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ImagePath)

    try {
        $resolved = Resolve-DefenderPath -Path $ImagePath -RequireExisting
        $hashBefore = (Get-FileHash -LiteralPath $resolved -Algorithm SHA256 -ErrorAction Stop).Hash
        $signature = Get-AuthenticodeSignature -LiteralPath $resolved -ErrorAction Stop
        $hashAfter = (Get-FileHash -LiteralPath $resolved -Algorithm SHA256 -ErrorAction Stop).Hash
        if ($hashBefore -ne $hashAfter) {
            return [pscustomobject][ordered]@{ Status = 'Unknown'; Message = '签名检查期间文件内容发生变化。'; FileHash = '' }
        }
        return [pscustomobject][ordered]@{ Status = [string]$signature.Status; Message = [string]$signature.StatusMessage; FileHash = $hashAfter }
    }
    catch {
        return [pscustomobject][ordered]@{ Status = 'Unknown'; Message = $_.Exception.Message; FileHash = '' }
    }
}

function ConvertTo-DefenderExecutablePath {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$CommandLine)

    $text = [Environment]::ExpandEnvironmentVariables($CommandLine.Trim())
    if ($text -match '^\s*"(?<path>[^"]+\.exe)"(?:\s|$)') { return $Matches.path }
    if ($text -match '^\s*(?<path>.+?\.exe)(?:\s|$)') { return $Matches.path.Trim('"') }
    return ''
}

function Get-DefenderPersistenceReferences {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ImagePath)

    $target = Get-ComparableDefenderPath -Path $ImagePath
    $references = @()
    $registryRoots = @(
        [pscustomobject]@{ Hive = [Microsoft.Win32.RegistryHive]::CurrentUser; View = [Microsoft.Win32.RegistryView]::Registry64; Prefix = 'HKCU64' },
        [pscustomobject]@{ Hive = [Microsoft.Win32.RegistryHive]::CurrentUser; View = [Microsoft.Win32.RegistryView]::Registry32; Prefix = 'HKCU32' },
        [pscustomobject]@{ Hive = [Microsoft.Win32.RegistryHive]::LocalMachine; View = [Microsoft.Win32.RegistryView]::Registry64; Prefix = 'HKLM64' },
        [pscustomobject]@{ Hive = [Microsoft.Win32.RegistryHive]::LocalMachine; View = [Microsoft.Win32.RegistryView]::Registry32; Prefix = 'HKLM32' }
    )
    foreach ($root in $registryRoots) {
        $baseKey = $null
        try {
            $baseKey = [Microsoft.Win32.RegistryKey]::OpenBaseKey($root.Hive, $root.View)
            foreach ($subPath in @('Software\Microsoft\Windows\CurrentVersion\Run', 'Software\Microsoft\Windows\CurrentVersion\RunOnce')) {
                $key = $baseKey.OpenSubKey($subPath, $false)
                if ($null -eq $key) { continue }
                try {
                    foreach ($name in $key.GetValueNames()) {
                        $raw = [string]$key.GetValue($name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
                        $exe = ConvertTo-DefenderExecutablePath -CommandLine $raw
                        if ([string]::IsNullOrWhiteSpace($exe)) { continue }
                        try { $resolved = Get-ComparableDefenderPath -Path $exe } catch { continue }
                        if (-not $resolved.Equals($target, [StringComparison]::OrdinalIgnoreCase)) { continue }
                        $location = '{0}\{1}\{2}' -f $root.Prefix, $subPath, $name
                        $references += [pscustomobject][ordered]@{ Kind = 'RegistryValue'; Location = $location; Name = [string]$name; ResolvedTarget = $resolved; Fingerprint = [string]$raw; ActionCount = 1; Hive = $root.Hive.ToString(); View = $root.View.ToString(); SubPath = $subPath }
                    }
                }
                finally { $key.Dispose() }
            }
        }
        catch { Write-DefenderLog -Level WARN -Component 'ExceptionCheck' -Message ('读取启动注册表失败：view={0} reason={1}' -f $root.View, $_.Exception.Message) }
        finally { if ($null -ne $baseKey) { $baseKey.Dispose() } }
    }

    foreach ($startup in @((Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Startup'), (Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\Startup'))) {
        if (-not (Test-Path -LiteralPath $startup -PathType Container)) { continue }
        foreach ($shortcut in @(Get-ChildItem -LiteralPath $startup -Filter '*.lnk' -File -Force -ErrorAction SilentlyContinue)) {
            try {
                $shell = New-Object -ComObject WScript.Shell
                $targetPath = [string]$shell.CreateShortcut($shortcut.FullName).TargetPath
                if ([string]::IsNullOrWhiteSpace($targetPath)) { continue }
                $resolved = Get-ComparableDefenderPath -Path $targetPath
                if ($resolved.Equals($target, [StringComparison]::OrdinalIgnoreCase)) {
                    $references += [pscustomobject][ordered]@{ Kind = 'Shortcut'; Location = $shortcut.FullName; Name = $shortcut.Name; ResolvedTarget = $resolved; Fingerprint = [string]$shortcut.LastWriteTimeUtc.Ticks; ActionCount = 1 }
                }
            }
            catch { Write-DefenderLog -Level WARN -Component 'ExceptionCheck' -Message ('无法解析启动快捷方式：{0}' -f $shortcut.FullName) }
        }
    }

    try {
        foreach ($service in @(Get-CimInstance -ClassName Win32_Service -ErrorAction Stop)) {
            $exe = ConvertTo-DefenderExecutablePath -CommandLine ([string]$service.PathName)
            if ([string]::IsNullOrWhiteSpace($exe)) { continue }
            try { $resolved = Get-ComparableDefenderPath -Path $exe } catch { continue }
            if ($resolved.Equals($target, [StringComparison]::OrdinalIgnoreCase)) {
                $references += [pscustomobject][ordered]@{ Kind = 'Service'; Location = [string]$service.Name; Name = [string]$service.DisplayName; ResolvedTarget = $resolved; Fingerprint = [string]$service.PathName; ActionCount = 1 }
            }
        }
    }
    catch { Write-DefenderLog -Level WARN -Component 'ExceptionCheck' -Message ('读取服务失败：{0}' -f $_.Exception.Message) }

    try {
        foreach ($task in @(Get-ScheduledTask -ErrorAction Stop)) {
            $actions = @($task.Actions | Where-Object { $_.CimClass.CimClassName -match 'ExecAction' })
            if ($actions.Count -eq 0) { continue }
            $resolvedTargets = @()
            foreach ($action in $actions) {
                $exe = ConvertTo-DefenderExecutablePath -CommandLine ([string]$action.Execute)
                if ([string]::IsNullOrWhiteSpace($exe)) { $resolvedTargets += ''; continue }
                try { $resolvedTargets += (Get-ComparableDefenderPath -Path $exe) } catch { $resolvedTargets += '' }
            }
            $matches = @($resolvedTargets | Where-Object { $_.Equals($target, [StringComparison]::OrdinalIgnoreCase) }).Count
            if ($matches -eq 0) { continue }
            $taskPath = [string]$task.TaskPath + [string]$task.TaskName
            $allActionsMatch = ($matches -eq $resolvedTargets.Count -and @($task.Actions).Count -eq $actions.Count)
            $references += [pscustomobject][ordered]@{ Kind = 'ScheduledTask'; Location = $taskPath; TaskPath = [string]$task.TaskPath; TaskName = [string]$task.TaskName; Name = [string]$task.TaskName; ResolvedTarget = $target; Fingerprint = (($resolvedTargets -join '|') + '|' + $actions.Count); ActionCount = [int]$task.Actions.Count; AllActionsMatch = $allActionsMatch }
        }
    }
    catch { Write-DefenderLog -Level WARN -Component 'ExceptionCheck' -Message ('读取计划任务失败：{0}' -f $_.Exception.Message) }
    return $references
}

function Test-DefenderExceptionProtectedDirectory {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Path, [Parameter(Mandatory = $true)][string]$ToolRoot)

    $candidate = Get-ComparableDefenderPath -Path $Path
    $toolPath = Get-ComparableDefenderPath -Path $ToolRoot
    $toolAncestors = @($toolPath)
    $ancestor = Split-Path -Parent $toolPath
    while (-not [string]::IsNullOrWhiteSpace($ancestor)) {
        $toolAncestors += $ancestor
        $nextAncestor = Split-Path -Parent $ancestor
        if ($nextAncestor -eq $ancestor) { break }
        $ancestor = $nextAncestor
    }
    $roots = @(
        [System.IO.Path]::GetPathRoot($candidate), $env:windir, (Join-Path $env:SystemDrive 'Windows'),
        $toolAncestors,
        [Environment]::GetFolderPath('UserProfile'), [Environment]::GetFolderPath('Desktop'),
        [Environment]::GetFolderPath('MyDocuments'), (Join-Path $env:USERPROFILE 'Downloads'),
        $env:ProgramFiles, ${env:ProgramFiles(x86)}
    ) | Where-Object { -not [string]::IsNullOrWhiteSpace($_) } | Select-Object -Unique
    foreach ($root in $roots) {
        try {
            $normalized = Get-ComparableDefenderPath -Path $root
            if ($candidate.Equals($normalized, [StringComparison]::OrdinalIgnoreCase)) { return $true }
            if ($normalized.Equals($toolPath, [StringComparison]::OrdinalIgnoreCase) -and
                (Test-DefenderPathWithinRoot -Candidate $candidate -Root $normalized)) { return $true }
            if (($normalized -ieq $env:windir -or $normalized -ieq (Join-Path $env:SystemDrive 'Windows')) -and
                (Test-DefenderPathWithinRoot -Candidate $candidate -Root $normalized)) { return $true }
        }
        catch { }
    }
    return $false
}

function Get-DefenderProcessDirectoryPreview {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ImagePath, [Parameter(Mandatory = $true)][string]$ToolRoot)

    $image = Resolve-DefenderPath -Path $ImagePath -RequireExisting
    $parent = [System.IO.Path]::GetDirectoryName($image)
    $pathCursor = $parent
    while (-not [string]::IsNullOrWhiteSpace($pathCursor)) {
        $pathItem = Get-Item -LiteralPath $pathCursor -Force -ErrorAction Stop
        if ($pathItem.Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw ('父目录路径经过重解析点，无法安全枚举：{0}' -f $pathCursor)
        }
        $nextPath = Split-Path -Parent $pathCursor
        if ([string]::IsNullOrWhiteSpace($nextPath) -or $nextPath -eq $pathCursor) { break }
        $pathCursor = $nextPath
    }
    $items = @()
    $stack = New-Object System.Collections.Stack
    $stack.Push($parent)
    while ($stack.Count -gt 0) {
        if (Test-DefenderExceptionCheckCancellation) { throw '用户取消了目录预览。' }
        $directory = [string]$stack.Pop()
        foreach ($item in @(Get-ChildItem -LiteralPath $directory -Force -ErrorAction Stop)) {
            if (Test-DefenderExceptionCheckCancellation) { throw '用户取消了目录预览。' }
            $relative = $item.FullName.Substring($parent.Length).TrimStart('\', '/')
            $reparse = [bool]($item.Attributes -band [IO.FileAttributes]::ReparsePoint)
            $isDirectory = [bool]$item.PSIsContainer
            $length = if ($isDirectory) { [int64]0 } else { [int64]$item.Length }
            $items += [pscustomobject][ordered]@{ RelativePath = $relative; FullName = $item.FullName; IsDirectory = $isDirectory; IsReparsePoint = $reparse; Length = $length; Attributes = [string]$item.Attributes; LastWriteUtcTicks = [int64]$item.LastWriteTimeUtc.Ticks }
            if ($isDirectory -and -not $reparse) { $stack.Push($item.FullName) }
        }
    }
    $fingerprintText = ($items | Sort-Object RelativePath | ForEach-Object { '{0}|{1}|{2}|{3}|{4}|{5}' -f $_.RelativePath, $_.IsDirectory, $_.IsReparsePoint, $_.Length, $_.Attributes, $_.LastWriteUtcTicks }) -join "`n"
    $sha = [Security.Cryptography.SHA256]::Create()
    try { $fingerprint = [Convert]::ToBase64String($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($fingerprintText))) } finally { $sha.Dispose() }
    [int64]$totalBytes = 0
    foreach ($item in $items) { $totalBytes += $item.Length }
    return [pscustomobject][ordered]@{
        ImagePath = $image; ParentDirectory = $parent; Items = $items
        FileCount = @($items | Where-Object { -not $_.IsDirectory }).Count
        DirectoryCount = @($items | Where-Object { $_.IsDirectory }).Count
        TotalBytes = $totalBytes; Fingerprint = $fingerprint
        IsProtected = (Test-DefenderExceptionProtectedDirectory -Path $parent -ToolRoot $ToolRoot)
    }
}

function Test-DefenderProcessDirectoryUnchanged {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][object]$Preview, [Parameter(Mandatory = $true)][string]$ToolRoot)
    try {
        if (-not (Test-Path -LiteralPath $Preview.ParentDirectory -PathType Container)) { return $false }
        $current = Get-DefenderProcessDirectoryPreview -ImagePath $Preview.ImagePath -ToolRoot $ToolRoot
        return $current.Fingerprint -eq $Preview.Fingerprint
    }
    catch { return $false }
}

function Stop-DefenderHighResourceProcess {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][object]$Candidate, [Parameter(Mandatory = $true)][string]$ToolRoot)

    try {
        $processTreeIds = @([int]$PID)
        $processTreeReadable = $true
        try {
            $allProcesses = @(Get-CimInstance -ClassName Win32_Process -ErrorAction Stop)
            $changed = $true
            while ($changed) {
                $changed = $false
                foreach ($entry in $allProcesses) {
                    if ([int]$entry.ParentProcessId -in $processTreeIds -and [int]$entry.ProcessId -notin $processTreeIds) {
                        $processTreeIds += [int]$entry.ProcessId
                        $changed = $true
                    }
                }
            }
        }
        catch { $processTreeReadable = $false }
        if (-not $processTreeReadable) {
            return [pscustomobject]@{ Status = 'Skipped'; ProcessId = $Candidate.ProcessId; Message = '无法核验维护工具进程树，按保护规则跳过。' }
        }
        if ([int]$Candidate.ProcessId -in $processTreeIds) {
            return [pscustomobject]@{ Status = 'Skipped'; ProcessId = $Candidate.ProcessId; Message = '维护工具进程树受到保护。' }
        }
        $process = Get-Process -Id $Candidate.ProcessId -ErrorAction Stop
        $startTicks = $process.StartTime.ToUniversalTime().Ticks
        $path = [string]$process.Path
        if ($startTicks -ne $Candidate.StartTimeTicks -or -not [string]::Equals($path, $Candidate.ImagePath, [StringComparison]::OrdinalIgnoreCase)) {
            return [pscustomobject]@{ Status = 'IdentityChanged'; ProcessId = $Candidate.ProcessId; Message = 'PID、启动时间或映像路径已变化。' }
        }
        $protectedNames = @('system', 'registry', 'smss', 'csrss', 'wininit', 'services', 'lsass', 'winlogon', 'fontdrvhost', 'dwm')
        if ($Candidate.Name -ieq 'explorer' -or $Candidate.Name -in $protectedNames -or $Candidate.ProcessId -eq $PID -or
            (Test-DefenderPathWithinRoot -Candidate $Candidate.ImagePath -Root $env:windir) -or
            (Test-DefenderPathWithinRoot -Candidate $Candidate.ImagePath -Root $ToolRoot)) {
            return [pscustomobject]@{ Status = 'Skipped'; ProcessId = $Candidate.ProcessId; Message = '受保护进程不能结束。' }
        }
        $signature = Get-DefenderProcessAuthenticodeState -ImagePath $Candidate.ImagePath
        if ($signature.Status -notin @('NotSigned', 'HashMismatch', 'NotTrusted') -or $signature.FileHash -ne $Candidate.FileHash) {
            return [pscustomobject]@{ Status = 'IdentityChanged'; ProcessId = $Candidate.ProcessId; Message = '文件哈希或签名状态已变化。' }
        }
        Stop-Process -InputObject $process -Force -ErrorAction Stop
        $process.WaitForExit(10000) | Out-Null
        if (-not $process.HasExited) { return [pscustomobject]@{ Status = 'Failed'; ProcessId = $Candidate.ProcessId; Message = '等待进程退出超时。' } }
        return [pscustomobject]@{ Status = 'Stopped'; ProcessId = $Candidate.ProcessId; Message = '进程已结束。' }
    }
    catch { return [pscustomobject]@{ Status = 'Failed'; ProcessId = $Candidate.ProcessId; Message = $_.Exception.Message } }
}

function Remove-DefenderPersistenceReferences {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][object]$Candidate, [Parameter(Mandatory = $true)][object[]]$References)

    $results = @()
    foreach ($reference in $References) {
        if (Test-DefenderExceptionCheckCancellation) {
            $results += [pscustomobject]@{ Location = $reference.Location; Status = 'Cancelled'; Message = '用户请求取消，后续引用未处理。' }
            break
        }
        try {
            switch ($reference.Kind) {
                'RegistryValue' {
                    $hive = [Microsoft.Win32.RegistryHive]::$($reference.Hive)
                    $view = [Microsoft.Win32.RegistryView]::$($reference.View)
                    $baseKey = [Microsoft.Win32.RegistryKey]::OpenBaseKey($hive, $view)
                    try {
                        $key = $baseKey.OpenSubKey($reference.SubPath, $true)
                        if ($null -eq $key) { throw '注册表键不存在。' }
                        try {
                            $value = [string]$key.GetValue($reference.Name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
                            if ($value -cne $reference.Fingerprint) { throw '注册表值在预览后发生变化。' }
                            $key.DeleteValue($reference.Name, $false)
                        }
                        finally { $key.Dispose() }
                    }
                    finally { $baseKey.Dispose() }
                }
                'Shortcut' {
                    $file = Get-Item -LiteralPath $reference.Location -ErrorAction Stop
                    if ([string]$file.LastWriteTimeUtc.Ticks -cne $reference.Fingerprint) { throw '快捷方式在预览后发生变化。' }
                    $shell = New-Object -ComObject WScript.Shell
                    $currentTarget = [string]$shell.CreateShortcut($reference.Location).TargetPath
                    if ([string]::IsNullOrWhiteSpace($currentTarget)) { throw '快捷方式目标在预览后发生变化。' }
                    $currentComparableTarget = Get-ComparableDefenderPath -Path $currentTarget
                    if (-not $currentComparableTarget.Equals($reference.ResolvedTarget, [StringComparison]::OrdinalIgnoreCase)) { throw '快捷方式目标在预览后发生变化。' }
                    Remove-Item -LiteralPath $reference.Location -Force -ErrorAction Stop
                }
                'Service' {
                    $service = Get-CimInstance -ClassName Win32_Service -Filter ("Name='{0}'" -f $reference.Location.Replace("'", "''")) -ErrorAction Stop
                    if ($null -eq $service -or [string]$service.PathName -cne $reference.Fingerprint) { throw '服务配置在预览后发生变化。' }
                    & sc.exe delete $reference.Location | Out-Null
                    if ($LASTEXITCODE -ne 0) { throw "sc.exe delete exited with $LASTEXITCODE" }
                }
                'ScheduledTask' {
                    if (-not $reference.AllActionsMatch) { throw '任务包含非目标动作，仅报告不删除。' }
                    $taskPath = $reference.TaskPath
                    $taskName = $reference.TaskName
                    $task = Get-ScheduledTask -TaskPath $taskPath -TaskName $taskName -ErrorAction Stop
                    $currentTargets = @()
                    foreach ($action in $task.Actions) {
                        $executable = ConvertTo-DefenderExecutablePath -CommandLine ([string]$action.Execute)
                        if ([string]::IsNullOrWhiteSpace($executable)) { $currentTargets += ''; continue }
                        try { $currentTargets += (Get-ComparableDefenderPath -Path $executable) } catch { $currentTargets += '' }
                    }
                    $current = ($currentTargets -join '|') + '|' + $currentTargets.Count
                    if ($current -cne $reference.Fingerprint) { throw '计划任务动作在预览后发生变化。' }
                    Unregister-ScheduledTask -TaskPath $taskPath -TaskName $taskName -Confirm:$false -ErrorAction Stop
                }
            }
            $results += [pscustomobject]@{ Location = $reference.Location; Status = 'Deleted'; Message = '精确匹配引用已移除。' }
        }
        catch { $results += [pscustomobject]@{ Location = $reference.Location; Status = 'Skipped'; Message = $_.Exception.Message } }
    }
    return $results
}

function Test-DefenderOtherProcessInDirectory {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Directory, [Parameter(Mandatory = $true)][int[]]$ConfirmedProcessIds)

    $others = @()
    try { $processes = @(Get-CimInstance -ClassName Win32_Process -ErrorAction Stop) }
    catch { throw ('无法核验目录占用进程：{0}' -f $_.Exception.Message) }
    foreach ($process in $processes) {
        $processId = [int]$process.ProcessId
        if ($processId -in $ConfirmedProcessIds) { continue }
        $imagePath = [string]$process.ExecutablePath
        if ([string]::IsNullOrWhiteSpace($imagePath)) {
            if ($processId -notin @(0, 4)) { $others += [pscustomobject]@{ ProcessId = $processId; Name = [string]$process.Name; ImagePath = ''; UnknownPath = $true } }
            continue
        }
        try {
            if (Test-DefenderPathWithinRoot -Candidate $imagePath -Root $Directory) { $others += [pscustomobject]@{ ProcessId = $processId; Name = [string]$process.Name; ImagePath = $imagePath } }
        }
        catch { }
    }
    return $others
}

function Remove-DefenderProcessParentDirectory {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][object]$Preview, [Parameter(Mandatory = $true)][string]$ToolRoot, [Parameter(Mandatory = $true)][int[]]$ConfirmedProcessIds)

    if ($Preview.IsProtected -or (Test-DefenderExceptionProtectedDirectory -Path $Preview.ParentDirectory -ToolRoot $ToolRoot)) {
        return [pscustomobject]@{ Status = 'Skipped'; Message = '目标父目录属于保护路径。'; Items = @() }
    }
    try { $otherProcesses = @(Test-DefenderOtherProcessInDirectory -Directory $Preview.ParentDirectory -ConfirmedProcessIds $ConfirmedProcessIds) }
    catch { return [pscustomobject]@{ Status = 'Skipped'; Message = $_.Exception.Message; Items = @() } }
    if ($otherProcesses.Count -gt 0) {
        $ids = @($otherProcesses | ForEach-Object { if ($_.UnknownPath) { '{0} (映像路径未知)' -f $_.ProcessId } else { $_.ProcessId } }) -join ', '
        return [pscustomobject]@{ Status = 'Skipped'; Message = "目录仍有其他进程运行：$ids"; Items = @() }
    }
    if (-not (Test-DefenderProcessDirectoryUnchanged -Preview $Preview -ToolRoot $ToolRoot)) {
        return [pscustomobject]@{ Status = 'Skipped'; Message = '父目录在确认后发生变化。'; Items = @() }
    }
    $outcomes = @()
    $ordered = @($Preview.Items | Sort-Object { $_.RelativePath.Split('\').Count } -Descending)
    foreach ($item in $ordered) {
        if (Test-DefenderExceptionCheckCancellation) {
            $outcomes += [pscustomobject]@{ Path = $item.FullName; Status = 'Cancelled'; Message = '用户请求取消，剩余目录项目未处理。' }
            break
        }
        try {
            $current = Resolve-DefenderPath -Path $item.FullName
            if (-not (Test-DefenderPathWithinRoot -Candidate $current -Root $Preview.ParentDirectory) -or
                [string]::Equals($current, (Get-ComparableDefenderPath -Path $Preview.ParentDirectory), [StringComparison]::OrdinalIgnoreCase)) { throw '项目路径越出目标目录。' }
            $currentItem = Get-Item -LiteralPath $current -Force -ErrorAction Stop
            $currentReparse = [bool]($currentItem.Attributes -band [IO.FileAttributes]::ReparsePoint)
            if ($currentReparse -ne [bool]$item.IsReparsePoint -or [bool]$currentItem.PSIsContainer -ne [bool]$item.IsDirectory -or
                [string]$currentItem.Attributes -cne [string]$item.Attributes -or [int64]$currentItem.LastWriteTimeUtc.Ticks -ne [int64]$item.LastWriteUtcTicks -or
                (-not $item.IsDirectory -and [int64]$currentItem.Length -ne [int64]$item.Length)) { throw '项目在确认后发生变化。' }
            if ($item.IsReparsePoint) {
                Remove-Item -LiteralPath $current -Force -ErrorAction Stop
            }
            elseif ($item.IsDirectory) {
                [System.IO.Directory]::Delete($current, $false)
            }
            else {
                [System.IO.File]::Delete($current)
            }
            $outcomes += [pscustomobject]@{ Path = $item.FullName; Status = 'Deleted' }
        }
        catch { $outcomes += [pscustomobject]@{ Path = $item.FullName; Status = 'Failed'; Message = $_.Exception.Message } }
    }
    if (Test-DefenderExceptionCheckCancellation) {
        $outcomes += [pscustomobject]@{ Path = $Preview.ParentDirectory; Status = 'Cancelled'; Message = '用户请求取消，未删除父目录。' }
    }
    else {
        try {
            [System.IO.Directory]::Delete($Preview.ParentDirectory, $false)
            $outcomes += [pscustomobject]@{ Path = $Preview.ParentDirectory; Status = 'Deleted' }
        }
        catch { $outcomes += [pscustomobject]@{ Path = $Preview.ParentDirectory; Status = 'Failed'; Message = $_.Exception.Message } }
    }
    $status = if (@($outcomes | Where-Object Status -in @('Failed', 'Cancelled')).Count -gt 0) { 'Partial' } else { 'Deleted' }
    return [pscustomobject]@{ Status = $status; Message = '使用 Windows 普通删除；文件数据可能仍可恢复。'; Items = $outcomes }
}

function Get-DefenderHighResourceCandidateGroupPreviews {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][AllowEmptyCollection()][object[]]$Candidates,
        [Parameter(Mandatory = $true)][string]$ToolRoot
    )

    $reportDirectory = Ensure-DefenderDirectory -Path (Join-Path $ToolRoot ('reports\' + (Get-Date -Format 'yyyyMMdd')))
    $stamp = Get-Date -Format 'yyyyMMddHHmmssfff'
    $manifestPath = Join-Path $reportDirectory ('ExceptionCheckManifest{0}.json' -f $stamp)
    $actionReportPath = Join-Path $reportDirectory ('ExceptionCheckActions{0}.jsonl' -f $stamp)
    $groupsByKey = [System.Collections.Generic.Dictionary[string, object]]::new([StringComparer]::OrdinalIgnoreCase)
    $manifestItems = [System.Collections.Generic.List[object]]::new()
    $eligibleCandidates = @($Candidates | Where-Object { $_.CandidateEligible -and $_.IdentityReadable })

    foreach ($candidate in $eligibleCandidates) {
        if (Test-DefenderExceptionCheckCancellation) { break }
        $directoryPreview = $null
        $references = @()
        $previewStatus = 'Ready'
        $previewMessage = ''
        $parentDirectory = ''
        $directoryKey = 'UNKNOWN:{0}' -f [int]$candidate.ProcessId
        try {
            $directoryPreview = Get-DefenderProcessDirectoryPreview -ImagePath $candidate.ImagePath -ToolRoot $ToolRoot
            $parentDirectory = [string]$directoryPreview.ParentDirectory
            $directoryKey = Get-ComparableDefenderPath -Path $parentDirectory
        }
        catch {
            $previewStatus = 'Failed'
            $previewMessage = '目录预览失败：' + $_.Exception.Message
        }
        try {
            $references = @(Get-DefenderPersistenceReferences -ImagePath $candidate.ImagePath)
        }
        catch {
            $previewStatus = 'Failed'
            if ($previewMessage) { $previewMessage += '；' }
            $previewMessage += '持久化引用读取失败：' + $_.Exception.Message
        }

        if (-not $groupsByKey.ContainsKey($directoryKey)) {
            $groupsByKey[$directoryKey] = [pscustomobject]@{
                DirectoryKey = $directoryKey
                ParentDirectory = $parentDirectory
                CandidateList = [System.Collections.Generic.List[object]]::new()
                ReferenceList = [System.Collections.Generic.List[object]]::new()
                DirectoryPreview = $directoryPreview
                PreviewStatus = $previewStatus
                PreviewMessage = $previewMessage
                ManifestPath = $manifestPath
                ActionReportPath = $actionReportPath
            }
        }
        $group = $groupsByKey[$directoryKey]
        $group.CandidateList.Add($candidate)
        if ($previewStatus -ne 'Ready') {
            $group.PreviewStatus = 'Failed'
            if ($group.PreviewMessage -notmatch [regex]::Escape($previewMessage)) {
                if ($group.PreviewMessage) { $group.PreviewMessage += '；' }
                $group.PreviewMessage += $previewMessage
            }
        }
        elseif ($null -ne $directoryPreview) {
            if ($null -eq $group.DirectoryPreview) { $group.DirectoryPreview = $directoryPreview }
            elseif ($group.DirectoryPreview.Fingerprint -ne $directoryPreview.Fingerprint) {
                $group.PreviewStatus = 'Failed'
                $group.PreviewMessage = '同一父目录的候选预览指纹不一致，禁止处置。'
            }
        }

        foreach ($reference in $references) {
            $group.ReferenceList.Add([pscustomobject]@{
                CandidateProcessId = [int]$candidate.ProcessId
                CandidateStartTimeTicks = [int64]$candidate.StartTimeTicks
                CandidateImagePath = [string]$candidate.ImagePath
                Reference = $reference
            })
        }
        if ($null -ne $directoryPreview) {
            foreach ($item in $directoryPreview.Items) {
                $manifestItems.Add([pscustomobject]@{
                    ProcessId = [int]$candidate.ProcessId
                    ParentDirectory = $parentDirectory
                    Item = $item
                })
            }
        }
    }

    $groups = @($groupsByKey.Values | ForEach-Object {
        [pscustomobject]@{
            DirectoryKey = $_.DirectoryKey
            ParentDirectory = $_.ParentDirectory
            Candidates = @($_.CandidateList.ToArray())
            References = @($_.ReferenceList.ToArray())
            DirectoryPreview = $_.DirectoryPreview
            PreviewStatus = $_.PreviewStatus
            PreviewMessage = $_.PreviewMessage
            ManifestPath = $_.ManifestPath
            ActionReportPath = $_.ActionReportPath
        }
    } | Sort-Object ParentDirectory)
    ConvertTo-Json -InputObject @($manifestItems.ToArray()) -Depth 10 | Set-Content -LiteralPath $manifestPath -Encoding UTF8
    return [pscustomobject]@{
        Groups = $groups
        EligibleCandidates = $eligibleCandidates
        NonEligibleCandidates = @($Candidates | Where-Object { -not $_.CandidateEligible -or -not $_.IdentityReadable })
        ManifestPath = $manifestPath
        ActionReportPath = $actionReportPath
        Cancelled = (Test-DefenderExceptionCheckCancellation)
    }
}

function Invoke-DefenderHighResourceCandidateGroupRemediation {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][object]$Group,
        [Parameter(Mandatory = $true)][object[]]$SelectedCandidates,
        [Parameter(Mandatory = $true)][AllowEmptyCollection()][object[]]$SelectedReferences,
        [Parameter(Mandatory = $true)][bool]$DeleteParentDirectory,
        [Parameter(Mandatory = $true)][string]$ToolRoot
    )

    $candidateResults = [System.Collections.Generic.List[object]]::new()
    $persistenceResults = [System.Collections.Generic.List[object]]::new()
    $directoryResult = $null
    if ($Group.PreviewStatus -ne 'Ready' -or $null -eq $Group.DirectoryPreview) {
        return [pscustomobject]@{ CandidateResults = @(); PersistenceResults = @(); DirectoryResult = $null; Status = 'Skipped'; Message = [string]$Group.PreviewMessage }
    }
    if (-not (Test-DefenderAdministrator)) {
        return [pscustomobject]@{ CandidateResults = @(); PersistenceResults = @(); DirectoryResult = $null; Status = 'Skipped'; Message = '当前权限只允许查看，不能执行异常应用处置。' }
    }

    $groupById = @{}
    foreach ($candidate in $Group.Candidates) { $groupById[[int]$candidate.ProcessId] = $candidate }
    $selectedById = @{}
    foreach ($candidate in $SelectedCandidates) {
        $processId = [int]$candidate.ProcessId
        if (-not $groupById.ContainsKey($processId)) {
            return [pscustomobject]@{ CandidateResults = @(); PersistenceResults = @(); DirectoryResult = $null; Status = 'Skipped'; Message = '所选进程不属于当前目录组。' }
        }
        $expected = $groupById[$processId]
        if ($candidate.StartTimeTicks -ne $expected.StartTimeTicks -or
            -not [string]::Equals([string]$candidate.ImagePath, [string]$expected.ImagePath, [StringComparison]::OrdinalIgnoreCase) -or
            $candidate.FileHash -ne $expected.FileHash) {
            return [pscustomobject]@{ CandidateResults = @(); PersistenceResults = @(); DirectoryResult = $null; Status = 'Skipped'; Message = '所选进程数据与本次扫描结果不一致。' }
        }
        $selectedById[$processId] = $expected
    }
    if ($selectedById.Count -eq 0) {
        return [pscustomobject]@{ CandidateResults = @(); PersistenceResults = @(); DirectoryResult = $null; Status = 'Skipped'; Message = '未选择异常候选。' }
    }

    $selectedReferencesById = @{}
    foreach ($selection in $SelectedReferences) {
        $processId = [int]$selection.CandidateProcessId
        if (-not $selectedById.ContainsKey($processId)) {
            return [pscustomobject]@{ CandidateResults = @(); PersistenceResults = @(); DirectoryResult = $null; Status = 'Skipped'; Message = '所选持久化引用不属于已选进程。' }
        }
        $expectedReference = @($Group.References | Where-Object {
                [int]$_.CandidateProcessId -eq $processId -and
                [string]::Equals([string]$_.Reference.Kind, [string]$selection.Reference.Kind, [StringComparison]::Ordinal) -and
                [string]::Equals([string]$_.Reference.Location, [string]$selection.Reference.Location, [StringComparison]::OrdinalIgnoreCase) -and
                [string]::Equals([string]$_.Reference.Fingerprint, [string]$selection.Reference.Fingerprint, [StringComparison]::Ordinal)
            } | Select-Object -First 1)
        if ($expectedReference.Count -eq 0) {
            return [pscustomobject]@{ CandidateResults = @(); PersistenceResults = @(); DirectoryResult = $null; Status = 'Skipped'; Message = '所选持久化引用与本次预览不一致。' }
        }
        if (-not $selectedReferencesById.ContainsKey($processId)) { $selectedReferencesById[$processId] = [System.Collections.Generic.List[object]]::new() }
        $selectedReferencesById[$processId].Add($expectedReference[0].Reference)
    }

    $stoppedIds = [System.Collections.Generic.List[int]]::new()
    $orderedCandidates = @($selectedById.Values)
    for ($candidateIndex = 0; $candidateIndex -lt $orderedCandidates.Count; $candidateIndex++) {
        $candidate = $orderedCandidates[$candidateIndex]
        if (Test-DefenderExceptionCheckCancellation) {
            for ($pendingIndex = $candidateIndex; $pendingIndex -lt $orderedCandidates.Count; $pendingIndex++) {
                $pendingCandidate = $orderedCandidates[$pendingIndex]
                $candidateResults.Add([pscustomobject]@{ ProcessId = [int]$pendingCandidate.ProcessId; Status = 'Cancelled'; Message = '用户请求取消，该候选尚未开始处置。' })
            }
            break
        }
        $stopResult = Stop-DefenderHighResourceProcess -Candidate $candidate -ToolRoot $ToolRoot
        $candidateResults.Add($stopResult)
        if ($stopResult.Status -eq 'Stopped') { $stoppedIds.Add([int]$candidate.ProcessId) }
        if ($stopResult.Status -eq 'Stopped' -and $selectedReferencesById.ContainsKey([int]$candidate.ProcessId)) {
            $referenceResults = @(Remove-DefenderPersistenceReferences -Candidate $candidate -References $selectedReferencesById[[int]$candidate.ProcessId].ToArray())
            foreach ($referenceResult in $referenceResults) {
                $referenceResult | Add-Member -NotePropertyName ProcessId -NotePropertyValue ([int]$candidate.ProcessId) -Force
                $persistenceResults.Add($referenceResult)
            }
        }
    }

    if ($DeleteParentDirectory) {
        $directoryAllowed = Test-DefenderHighResourceGroupDirectoryDeletionEligible -Group $Group -SelectedCandidates @($selectedById.Values) -StoppedProcessIds $stoppedIds.ToArray()
        if ($directoryAllowed -and -not (Test-DefenderExceptionCheckCancellation)) {
            $directoryResult = Remove-DefenderProcessParentDirectory -Preview $Group.DirectoryPreview -ToolRoot $ToolRoot -ConfirmedProcessIds $stoppedIds.ToArray()
        }
        else {
            $reason = if (Test-DefenderExceptionCheckCancellation) { '用户请求取消，未删除父目录。' } else { '必须选择并成功结束该目录组的全部异常候选，才允许删除整个父目录。' }
            $directoryResult = [pscustomobject]@{ Status = 'Skipped'; Message = $reason; Items = @() }
        }
    }

    $result = [pscustomobject]@{
        Directory = [string]$Group.ParentDirectory
        CandidateResults = @($candidateResults.ToArray())
        PersistenceResults = @($persistenceResults.ToArray())
        DirectoryResult = $directoryResult
        Status = 'Success'
        Message = '当前目录组处置完成。'
    }
    $directoryStatuses = if ($null -ne $result.DirectoryResult) { @($result.DirectoryResult.Status) } else { @() }
    $allStatuses = @($result.CandidateResults.Status) + @($result.PersistenceResults.Status) + $directoryStatuses
    if ($allStatuses | Where-Object { $_ -in @('Failed', 'Skipped', 'Cancelled', 'Partial') }) {
        $result.Status = if ($allStatuses -contains 'Cancelled') { 'Cancelled' } else { 'Partial' }
        $result.Message = '当前目录组处置部分完成；请查看逐项结果。普通删除后的文件数据可能仍可恢复。'
    }
    elseif ($DeleteParentDirectory) {
        $result.Message = '当前目录组处置完成。父目录使用普通删除，文件数据可能仍可恢复。'
    }

    $result | ConvertTo-Json -Depth 10 -Compress | Add-Content -LiteralPath $Group.ActionReportPath -Encoding UTF8
    foreach ($action in @($result.CandidateResults) + @($result.PersistenceResults) + @($result.DirectoryResult)) {
        if ($null -eq $action) { continue }
        $target = if ($action.PSObject.Properties['Location']) { $action.Location } elseif ($action.PSObject.Properties['Directory']) { $action.Directory } else { $action.ProcessId }
        Write-DefenderLog -Level $(if ($action.Status -in @('Failed', 'Skipped', 'Partial', 'Cancelled')) { 'WARN' } else { 'INFO' }) -Component 'ExceptionCheck' -Message ('处置结果：target={0} status={1} detail={2}' -f $target, $action.Status, $action.Message)
    }
    return $result
}

function Test-DefenderHighResourceGroupDirectoryDeletionEligible {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][object]$Group,
        [Parameter(Mandatory = $true)][object[]]$SelectedCandidates,
        [Parameter(Mandatory = $true)][int[]]$StoppedProcessIds
    )

    $eligibleIds = [System.Collections.Generic.HashSet[int]]::new()
    foreach ($candidate in @($Group.Candidates | Where-Object { $_.CandidateEligible -and $_.IdentityReadable })) {
        [void]$eligibleIds.Add([int]$candidate.ProcessId)
    }
    if ($eligibleIds.Count -eq 0) { return $false }

    $selectedIds = [System.Collections.Generic.HashSet[int]]::new()
    foreach ($candidate in $SelectedCandidates) {
        $processId = [int]$candidate.ProcessId
        if (-not $eligibleIds.Contains($processId)) { return $false }
        [void]$selectedIds.Add($processId)
    }
    if (-not $eligibleIds.SetEquals($selectedIds)) { return $false }

    $stoppedIds = [System.Collections.Generic.HashSet[int]]::new()
    foreach ($processId in $StoppedProcessIds) { [void]$stoppedIds.Add([int]$processId) }
    return $eligibleIds.SetEquals($stoppedIds)
}

function Invoke-DefenderHighResourceProcessCheck {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ToolRoot, [string]$CancelFile)

    $script:ExceptionCheckCancelFile = $CancelFile
    $script:ExceptionCheckCancelled = $false

    $reportDirectory = Ensure-DefenderDirectory -Path (Join-Path $ToolRoot ('reports\' + (Get-Date -Format 'yyyyMMdd')))
    $manifestPath = Join-Path $reportDirectory ('ExceptionCheckManifest{0}.json' -f (Get-Date -Format 'yyyyMMddHHmmssfff'))
    Write-DefenderLog -Component 'ExceptionCheck' -Message '开始采样进程：CPU 40% / 15 秒或私有内存 20% 触发签名检查。'
    $candidates = @(Get-DefenderHighResourceCandidates)
    if (Test-DefenderExceptionCheckCancellation) {
        return New-DefenderResult -Component 'ExceptionCheck' -Status 'Partial' -Message '用户取消了异常应用检查；取消前没有执行处置。' -Data ([pscustomobject]@{ Candidates = @(); Actions = @(); Cancelled = $true })
    }
    foreach ($candidate in $candidates) {
        Write-DefenderLog -Component 'ExceptionCheck' -Message ('资源候选：pid={0} name={1} path={2} cpuPercent={3} privateBytes={4} signature={5}' -f $candidate.ProcessId, $candidate.Name, $candidate.ImagePath, $candidate.CpuPercent, $candidate.PrivateBytes, $candidate.SignatureStatus)
    }
    $eligible = @($candidates | Where-Object CandidateEligible)
    $previews = @()
    $actions = @()
    foreach ($candidate in $eligible) {
        if (Test-DefenderExceptionCheckCancellation) { break }
        try {
            $candidate | Add-Member -NotePropertyName PersistenceReferences -NotePropertyValue @(Get-DefenderPersistenceReferences -ImagePath $candidate.ImagePath) -Force
            $candidate | Add-Member -NotePropertyName DirectoryPreview -NotePropertyValue (Get-DefenderProcessDirectoryPreview -ImagePath $candidate.ImagePath -ToolRoot $ToolRoot) -Force
            $previews += $candidate
        }
        catch {
            Write-DefenderLog -Level WARN -Component 'ExceptionCheck' -Message ('候选无法创建清理预览，仅报告：pid={0} reason={1}' -f $candidate.ProcessId, $_.Exception.Message)
            $actions += [pscustomobject]@{ ProcessId = $candidate.ProcessId; Status = 'Skipped'; Message = ('无法安全生成预览：' + $_.Exception.Message) }
        }
    }
    if (Test-DefenderExceptionCheckCancellation) {
        return New-DefenderResult -Component 'ExceptionCheck' -Status 'Partial' -Message '用户取消了异常应用检查；取消前没有执行处置。' -Data ([pscustomobject]@{ Candidates = $candidates; Actions = $actions; Cancelled = $true })
    }
    $previews | ForEach-Object { $_.DirectoryPreview.Items } | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $manifestPath -Encoding UTF8
    if (-not (Test-DefenderAdministrator)) {
        foreach ($candidate in $previews) { Write-DefenderLog -Component 'ExceptionCheck' -Message ('检测到签名异常进程，当前权限仅报告：pid={0} path={1} signature={2}' -f $candidate.ProcessId, $candidate.ImagePath, $candidate.SignatureStatus) }
        return New-DefenderResult -Component 'ExceptionCheck' -Status 'Partial' -Message '已完成只读检查；当前权限不足以确认或执行处置。' -Data ([pscustomobject]@{ Candidates = $candidates; ManifestPath = $manifestPath })
    }

    $groups = @($previews | Group-Object { Get-ComparableDefenderPath -Path $_.DirectoryPreview.ParentDirectory })
    $cancelRemaining = $false
    foreach ($group in $groups) {
        if ($cancelRemaining -or (Test-DefenderExceptionCheckCancellation)) { $cancelRemaining = $true; break }
        $groupCandidates = @($group.Group)
        $references = @($groupCandidates | ForEach-Object { $_.PersistenceReferences } | Group-Object { '{0}|{1}' -f $_.Kind, $_.Location } | ForEach-Object { $_.Group[0] })
        $preview = $groupCandidates[0].DirectoryPreview
        foreach ($mixedTask in @($references | Where-Object { $_.Kind -eq 'ScheduledTask' -and -not $_.AllActionsMatch })) {
            $actions += [pscustomobject]@{ Location = $mixedTask.Location; Status = 'Skipped'; Message = '计划任务包含其他动作，仅报告不删除。' }
        }
        if ($preview.IsProtected) {
            $actions += [pscustomobject]@{ Directory = $preview.ParentDirectory; Status = 'Skipped'; Message = '目标父目录属于保护路径，未执行处置。' }
            continue
        }
        $decision = Confirm-DefenderProcessRemediation -Candidates $groupCandidates -References $references -DirectoryPreview $preview -ManifestPath $manifestPath -ToolRoot $ToolRoot
        if ($decision -eq 'Cancel') { $cancelRemaining = $true; break }
        if ($decision -ne 'Yes') { $actions += [pscustomobject]@{ Directory = $preview.ParentDirectory; Status = 'Declined' }; continue }
        $stoppedIds = @()
        $allStopped = $true
        foreach ($candidate in $groupCandidates) {
            if (Test-DefenderExceptionCheckCancellation) { $cancelRemaining = $true; $allStopped = $false; break }
            $stopResult = Stop-DefenderHighResourceProcess -Candidate $candidate -ToolRoot $ToolRoot
            $actions += $stopResult
            if ($stopResult.Status -eq 'Stopped') { $stoppedIds += [int]$candidate.ProcessId } else { $allStopped = $false }
        }
        if ($stoppedIds.Count -gt 0 -and -not (Test-DefenderExceptionCheckCancellation)) {
            $stoppedReferences = @($groupCandidates | Where-Object { $_.ProcessId -in $stoppedIds } | ForEach-Object { $_.PersistenceReferences } | Group-Object { '{0}|{1}' -f $_.Kind, $_.Location } | ForEach-Object { $_.Group[0] })
            $actionableReferences = @($stoppedReferences | Where-Object { $_.Kind -ne 'ScheduledTask' -or $_.AllActionsMatch })
            $actions += @(Remove-DefenderPersistenceReferences -Candidate $groupCandidates[0] -References $actionableReferences)
        }
        if ($allStopped -and $stoppedIds.Count -eq $groupCandidates.Count) {
            $deleteResult = Remove-DefenderProcessParentDirectory -Preview $preview -ToolRoot $ToolRoot -ConfirmedProcessIds $stoppedIds
            $actions += $deleteResult
            foreach ($itemResult in $deleteResult.Items) {
                Write-DefenderLog -Level $(if ($itemResult.Status -in @('Failed', 'Cancelled')) { 'WARN' } else { 'INFO' }) -Component 'ExceptionCheck' -Message ('目录项目结果：path={0} status={1} detail={2}' -f $itemResult.Path, $itemResult.Status, $itemResult.Message)
            }
        }
        else { $actions += [pscustomobject]@{ Directory = $preview.ParentDirectory; Status = 'Skipped'; Message = '组内进程未全部成功结束，保留父目录。' } }
    }
    $allData = [pscustomobject]@{ Candidates = $candidates; Actions = $actions; ManifestPath = $manifestPath; NormalDeletionMayBeRecoverable = $true; Cancelled = $cancelRemaining }
    foreach ($action in $actions) {
        $target = if ($action.PSObject.Properties['Location']) { $action.Location } elseif ($action.PSObject.Properties['Directory']) { $action.Directory } else { $action.ProcessId }
        Write-DefenderLog -Level $(if ($action.Status -in @('Failed', 'Skipped', 'Partial')) { 'WARN' } else { 'INFO' }) -Component 'ExceptionCheck' -Message ('处置结果：target={0} status={1} detail={2}' -f $target, $action.Status, $action.Message)
    }
    $partial = $cancelRemaining -or @($actions | Where-Object { $_.Status -in @('Skipped', 'Failed', 'Partial') }).Count -gt 0
    $status = if ($partial) { 'Partial' } else { 'Success' }
    $message = if ($partial) { '检查或处置部分完成；请查看明细报告。普通删除后的文件数据可能仍可恢复。' } else { '异常应用检查完成。普通删除后的文件数据可能仍可恢复。' }
    return New-DefenderResult -Component 'ExceptionCheck' -Status $status -Message $message -Data $allData
}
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

