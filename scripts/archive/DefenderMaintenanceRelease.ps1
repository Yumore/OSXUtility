[CmdletBinding()]
param(
    [ValidateSet('Audit', 'Scan', 'ClamScan', 'CombinedScan', 'RootkitDetect', 'DefenderManage', 'PrepareMigration', 'ApplyMigration', 'SoftwareMove', 'DataMigration', 'Clean', 'PrepareWin11Upgrade', 'ApplyWin11UpgradeCompatibility', 'RevertWin11UpgradeCompatibility', 'UpdateDefinitions', 'RegisterAutoUpdate', 'UnregisterAutoUpdate')]
    [string]$Mode = 'Audit',

    [ValidateSet('Default', 'Quick', 'Full', 'Custom')]
    [string]$ScanLevel = 'Quick',

    [string]$CustomPath,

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

    [string]$Win11UpgradeRunId
)

Set-StrictMode -Version Latest

function Get-DefenderRuntimeToolRoot {
    [CmdletBinding()]
    param()

    $processPath = [Diagnostics.Process]::GetCurrentProcess().MainModule.FileName
    if (-not [string]::IsNullOrWhiteSpace($processPath) -and
        $processPath -notmatch '(?i)(^|\\)(powershell|powershell_ise|pwsh)\.exe$') {
        return (Split-Path -Parent $processPath)
    }

    if (-not [string]::IsNullOrWhiteSpace($PSScriptRoot) -and
        (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'modules'))) {
        return $PSScriptRoot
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
    if (-not [string]::IsNullOrWhiteSpace($TargetDrive) -and $Mode -ne 'DataMigration') {
        throw '-TargetDrive is only valid for DataMigration mode.'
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

function Register-DefenderAutoUpdateTask {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ToolRoot)

    $taskName = 'DefenderMaintenanceAutoUpdate'
    $processPath = [Diagnostics.Process]::GetCurrentProcess().MainModule.FileName
    $isCompiled = [bool]($processPath -and $processPath -notmatch '(?i)(^|\\)(powershell|pwsh)\.exe$')

    if ($isCompiled) {
        $execute = $processPath
        $argument = '-Mode UpdateDefinitions'
    }
    else {
        $execute = 'powershell.exe'
        $entryScript = Join-Path $ToolRoot 'InvokeDefenderMaintenance.ps1'
        $argument = '-NoLogo -NoProfile -ExecutionPolicy Bypass -File "{0}" -Mode UpdateDefinitions' -f $entryScript
    }

    $trigger = New-ScheduledTaskTrigger -Daily -At '03:00'
    $action = New-ScheduledTaskAction -Execute $execute -Argument $argument
    $principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
    $settings = New-ScheduledTaskSettingsSet -StartWhenAvailable -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
    Write-DefenderLog -Component 'AutoUpdate' -Message ('注册每日计划任务：name={0} execute={1} schedule=daily 03:00 principal=SYSTEM' -f $taskName, $execute)
    Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger -Principal $principal -Settings $settings -Force | Out-Null
    Write-DefenderLog -Component 'AutoUpdate' -Message ('每日计划任务注册完成：{0}' -f $taskName)

    return New-DefenderResult -Component 'AutoUpdate' -Status 'Success' -Message 'Daily auto-update task registered (runs every day at 03:00).' -Data ([pscustomobject][ordered]@{
        TaskName = $taskName
        Command  = "$execute $argument"
    })
}

function Unregister-DefenderAutoUpdateTask {
    [CmdletBinding()]
    param()

    $taskName = 'DefenderMaintenanceAutoUpdate'
    $existing = Get-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue
    if ($null -eq $existing) {
        Write-DefenderLog -Component 'AutoUpdate' -Message ('计划任务不存在，无需移除：{0}' -f $taskName)
        return New-DefenderResult -Component 'AutoUpdate' -Status 'Success' -Message 'No auto-update task was registered.' -Data ([pscustomobject][ordered]@{ TaskName = $taskName })
    }

    Write-DefenderLog -Component 'AutoUpdate' -Message ('开始移除计划任务：{0}' -f $taskName)
    Unregister-ScheduledTask -TaskName $taskName -Confirm:$false
    Write-DefenderLog -Component 'AutoUpdate' -Message ('计划任务已移除：{0}' -f $taskName)
    return New-DefenderResult -Component 'AutoUpdate' -Status 'Success' -Message 'Daily auto-update task removed.' -Data ([pscustomobject][ordered]@{ TaskName = $taskName })
}

$toolRoot = Get-DefenderRuntimeToolRoot

$script:EmbeddedDefenderConfigurations = @{
    'MigrationAllowlist.json' = 'ewogICJzY2hlbWFWZXJzaW9uIjogMSwKICAiY2FuZGlkYXRlcyI6IFtdLAogICJtYW51YWxSZWluc3RhbGxBY2tub3dsZWRnZW1lbnRzIjogW10KfQo='
    'CleanupPolicy.json' = 'ewogICJzY2hlbWFWZXJzaW9uIjogMSwKICAibWluaW11bUFnZURheXMiOiA3LAogICJlbmFibGVkQ2F0ZWdvcmllcyI6IFsKICAgICJVc2VyVGVtcCIsCiAgICAiV2luZG93c1RlbXAiLAogICAgIldpbmRvd3NFcnJvclJlcG9ydGluZyIKICBdLAogICJleGNsdWRlZENhdGVnb3JpZXMiOiBbCiAgICAiRG93bmxvYWRzIiwKICAgICJQcmVmZXRjaCIsCiAgICAiV2luZG93c1VwZGF0ZURhdGFTdG9yZSIsCiAgICAiRHJpdmVyQmFja3VwcyIsCiAgICAiRGVmZW5kZXJDYWNoZSIsCiAgICAiVXNlckRvY3VtZW50cyIsCiAgICAiQnJvd3NlckNhY2hlIgogIF0KfQo='
    'Win11UpgradeCompatibility.json' = 'ewogICJzY2hlbWFWZXJzaW9uIjogMSwKICAiZW5hYmxlZCI6IGZhbHNlLAogICJkZWZhdWx0V2FpdFRpbWVvdXRTZWNvbmRzIjogMTgwMCwKICAibWluaW11bVdhaXRUaW1lb3V0U2Vjb25kcyI6IDYwLAogICJtYXhpbXVtV2FpdFRpbWVvdXRTZWNvbmRzIjogNzIwMCwKICAicG9sbEludGVydmFsU2Vjb25kcyI6IDIKfQo='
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

    if ($File.Name -match '^run-.*-(\d+)-[0-9a-f]{6}(?:\.\d+)?\.log$') {
        try {
            Get-Process -Id ([int]$Matches[1]) -ErrorAction Stop | Out-Null
            return $true
        }
        catch { return $false }
    }
    if ($File.Name -match '^launcher-\d{8}\.log$' -and $File.LastWriteTime.Date -eq (Get-Date).Date) {
        return $true
    }
    return $false
}

function Invoke-DefenderLogRetention {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$LogDirectory)

    $cutoff = (Get-Date).AddDays(-$script:DefenderLogger.RetentionDays)
    $files = @(Get-ChildItem -LiteralPath $LogDirectory -File -Filter '*.log' -ErrorAction SilentlyContinue)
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

    $files = @(Get-ChildItem -LiteralPath $LogDirectory -File -Filter '*.log' -ErrorAction SilentlyContinue | Sort-Object LastWriteTime)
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

function Initialize-DefenderLogger {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][string]$RunId,
        [Parameter(Mandatory = $true)][string]$Mode
    )

    $logDirectory = Join-Path $ToolRoot 'loggers'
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
    $script:DefenderLogger.CurrentLogPath = Join-Path $logDirectory ('run-{0}.log' -f $RunId)
    $script:DefenderLogger.IsInitialized = $true

    $retentionMessages = @(Invoke-DefenderLogRetention -LogDirectory $logDirectory)
    Write-DefenderLog -Level INFO -Component 'Logger' -Message ('运行日志初始化完成：{0}' -f $script:DefenderLogger.CurrentLogPath)
    foreach ($retentionMessage in $retentionMessages) {
        Write-DefenderLog -Component 'Logger' -Message $retentionMessage
    }
}

function Write-DefenderLog {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][AllowEmptyString()][string]$Message,
        [ValidateSet('INFO', 'WARN', 'ERROR', 'DEBUG')][string]$Level = 'INFO',
        [string]$Component = 'Main'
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

        Write-Host $line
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
    param([Parameter(Mandatory = $true)][string]$RootPath)

    $pendingDirectories = New-Object System.Collections.Stack
    $pendingDirectories.Push((Resolve-DefenderPath -Path $RootPath -RequireExisting))

    while ($pendingDirectories.Count -gt 0) {
        $currentDirectory = [string]$pendingDirectories.Pop()
        $items = @()
        try {
            $items = @(Get-ChildItem -LiteralPath $currentDirectory -Force -ErrorAction Stop)
        }
        catch {
            Write-DefenderLog -Level WARN -Component 'FileAudit' -Message ('无法枚举目录：path={0} reason={1}' -f $currentDirectory, $_.Exception.Message)
            continue
        }
        foreach ($item in $items) {
            if (Test-DefenderReparsePoint -Path $item.FullName) {
                Write-DefenderLog -Level WARN -Component 'FileAudit' -Message ('安全规则跳过重解析项：{0}' -f $item.FullName)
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

    return ('{0}-{1}-{2}' -f (Get-Date -Format 'yyyyMMdd-HHmmss-fff'), $PID, ([guid]::NewGuid().ToString('N').Substring(0, 6)))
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
    param([Parameter(Mandatory = $true)][string]$Path)

    [Int64]$total = 0
    $fileCount = 0
    foreach ($file in @(Get-DefenderSafeFiles -RootPath $Path)) {
        Write-DefenderLog -Component 'FileAudit' -Message ('枚举文件：{0} ({1} bytes)' -f $file.FullName, $file.Length)
        $total += [Int64]$file.Length
        $fileCount++
    }
    Write-DefenderLog -Component 'FileAudit' -Message ('目录文件计数完成：{0} files={1} bytes={2}' -f $Path, $fileCount, $total)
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

    $reportsRoot = Ensure-DefenderDirectory -Path (Join-Path $ToolRoot 'reports')
    $baseName = '{0}-{1}' -f $RunData.RunId, $RunData.Mode.ToLowerInvariant()
    $jsonPath = Join-Path $reportsRoot ($baseName + '.json')
    $markdownPath = Join-Path $reportsRoot ($baseName + '.md')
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

    $reportsRoot = Ensure-DefenderDirectory -Path (Join-Path $ToolRoot 'reports')
    $csvPath = Join-Path $reportsRoot ($RunId + '-applications.csv')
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
        [switch]$NetworkOperation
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
            if (-not [string]::IsNullOrWhiteSpace($outputLine)) {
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
        $candidates += Join-Path $script:ClamAVToolRoot 'modules\ClamAV'
        $candidates += Join-Path $script:ClamAVToolRoot 'modules\third-party\clamav\1.4.6'
    }
    if (-not [string]::IsNullOrWhiteSpace($PSScriptRoot)) {
        $candidates += Join-Path $PSScriptRoot 'ClamAV'
        $candidates += Join-Path $PSScriptRoot 'third-party\clamav\1.4.6'
    }

    foreach ($candidate in ($candidates | Select-Object -Unique)) {
        if (Test-Path -LiteralPath (Join-Path $candidate 'clamscan.exe') -PathType Leaf) {
            return $candidate
        }
    }

    return $null
}

function Get-DefenderClamAVDataDirectory {
    [CmdletBinding()]
    param()

    if ([string]::IsNullOrWhiteSpace($script:ClamAVToolRoot)) {
        Write-DefenderLog -Level ERROR -Component 'ClamAV' -Message '未设置软件目录，无法创建本地病毒库目录。'
        return $null
    }

    $candidate = Join-Path $script:ClamAVToolRoot 'data\ClamAV'
    try {
        [System.IO.Directory]::CreateDirectory($candidate) | Out-Null
        [System.IO.Directory]::CreateDirectory((Join-Path $candidate 'database')) | Out-Null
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
        if (Test-Path -LiteralPath (Join-Path $DatabasePath $databaseFile) -PathType Leaf) {
            return $true
        }
    }
    return $false
}

function Get-DefenderClamAVScannerPath {
    [CmdletBinding()]
    param()

    $bundledDirectory = Get-DefenderBundledClamAVDirectory
    if (-not [string]::IsNullOrWhiteSpace($bundledDirectory)) {
        $bundledScanner = Join-Path $bundledDirectory 'clamscan.exe'
        if (Test-Path -LiteralPath $bundledScanner -PathType Leaf) {
            return $bundledScanner
        }
    }

    $scannerNames = @('clamscan.exe', 'clamdscan.exe')

    foreach ($scannerName in $scannerNames) {
        $command = Get-Command -Name $scannerName -ErrorAction SilentlyContinue
        if ($null -ne $command) {
            return $command.Source
        }
    }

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
            if (Test-Path -LiteralPath $candidatePath -PathType Leaf) {
                return $candidatePath
            }
        }
    }

    return $null
}

function Get-DefenderClamAVDatabasePath {
    [CmdletBinding()]
    param()

    $applicationDataDirectory = Get-DefenderClamAVDataDirectory
    $applicationDatabaseDirectory = if ([string]::IsNullOrWhiteSpace($applicationDataDirectory)) { $null } else { Join-Path $applicationDataDirectory 'database' }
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
        $configPath = Join-Path $applicationDataDirectory 'freshclam.conf'
        $databasePath = Join-Path $applicationDataDirectory 'database'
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
        [string]$ConfigDirectory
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
        'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*'
    )
    $applications = @()
    $seen = @{}
    $systemDriveRoot = $env:SystemDrive + [System.IO.Path]::DirectorySeparatorChar

    foreach ($uninstallRoot in $uninstallRoots) {
        Write-DefenderLog -Component 'MigrationAudit' -Message ('读取已安装程序注册表项：{0}' -f $uninstallRoot)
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
            Write-DefenderLog -Component 'MigrationAudit' -Message ('检查已安装程序：name={0} location={1}' -f $name, $installLocation)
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

function Get-DefenderSoftwareDirectoryScan {
    [CmdletBinding()]
    param(
        [string[]]$Roots,
        [string[]]$ExcludeNamePatterns,
        [int]$MinimumMegabytes = 50
    )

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

    foreach ($root in @($Roots)) {
        if ([string]::IsNullOrWhiteSpace($root) -or -not (Test-Path -LiteralPath $root -PathType Container)) {
            continue
        }

        foreach ($directory in @(Get-ChildItem -LiteralPath $root -Directory -Force -ErrorAction SilentlyContinue)) {
            Write-DefenderLog -Component 'SoftwareMoveAudit' -Message ('检查目录：{0}' -f $directory.FullName)
            $excluded = $false
            foreach ($pattern in @($ExcludeNamePatterns)) {
                if ($directory.Name -like $pattern) { $excluded = $true; break }
            }
            if ($excluded) { continue }

            [Int64]$byteCount = 0
            try { $byteCount = [Int64](Get-DefenderDirectoryByteCount -Path $directory.FullName) } catch { $byteCount = 0 }
            if ($byteCount -lt $minimumBytes) { continue }

            $isLink = $false
            try { $isLink = [bool](Test-DefenderReparsePoint -Path $directory.FullName) } catch { $isLink = $false }

            if ($isLink) {
                $suggestion = 'Already redirected (skip)'
            }
            elseif ($byteCount -ge 1073741824) {
                $suggestion = 'Move first (over 1 GB)'
            }
            elseif ($byteCount -ge 268435456) {
                $suggestion = 'Consider moving (over 256 MB)'
            }
            else {
                $suggestion = 'Small, may stay'
            }

            $entries += [pscustomobject][ordered]@{
                Name       = $directory.Name
                Path       = $directory.FullName
                Parent     = $root
                ByteCount  = $byteCount
                Megabytes  = [math]::Round($byteCount / 1MB, 1)
                IsLink     = $isLink
                Suggestion = $suggestion
            }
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

    $quarantineRoot = Ensure-DefenderDirectory -Path (Join-Path $ToolRoot 'quarantine\migration')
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
        [pscustomobject]@{ Label = 'Pictures';  Folder = 'Pictures';  ShellName = 'My Pictures';                             Fallback = [Environment]::GetFolderPath('MyPictures') }
        [pscustomobject]@{ Label = 'Music';     Folder = 'Music';     ShellName = 'My Music';                                Fallback = [Environment]::GetFolderPath('MyMusic') }
        [pscustomobject]@{ Label = 'Videos';    Folder = 'Videos';    ShellName = 'My Video';                                Fallback = [Environment]::GetFolderPath('MyVideos') }
        [pscustomobject]@{ Label = 'Favorites'; Folder = 'Favorites'; ShellName = 'Favorites';                               Fallback = [Environment]::GetFolderPath('Favorites') }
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
            Label  = $candidate.Label
            Folder = $candidate.Folder
            Path   = $path
        }
    }
    return $targets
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

        if (-not (Test-Path -LiteralPath $sourcePath)) {
            $results += New-DefenderResult -Component 'UserDataMigration' -Status 'Skipped' -Message "$($item.Label): source folder does not exist; skipped." -Data ([pscustomobject][ordered]@{
                Label = $item.Label; SourcePath = $sourcePath; TargetPath = $targetPath
            })
            continue
        }

        try {
            if (Test-DefenderReparsePoint -Path $sourcePath) {
                $existingTarget = ''
                $linkItem = Get-Item -LiteralPath $sourcePath -Force -ErrorAction SilentlyContinue
                if ($null -ne $linkItem) { $existingTarget = [string]$linkItem.Target }
                $results += New-DefenderResult -Component 'UserDataMigration' -Status 'Skipped' -Message "$($item.Label): already a directory junction; skipped." -Data ([pscustomobject][ordered]@{
                    Label = $item.Label; SourcePath = $sourcePath; TargetPath = $existingTarget
                })
                continue
            }

            [Int64]$byteCount = 0
            try { $byteCount = [Int64](Get-DefenderDirectoryByteCount -Path $sourcePath) } catch { $byteCount = 0 }

            if (-not $Apply) {
                $results += New-DefenderResult -Component 'UserDataMigration' -Status 'Preview' -Message ("{0}: would move to {1} ({2} MB) and leave a directory junction behind." -f $item.Label, $targetPath, [math]::Round($byteCount / 1MB, 1)) -Data ([pscustomobject][ordered]@{
                    Label = $item.Label; SourcePath = $sourcePath; TargetPath = $targetPath; ByteCount = $byteCount
                })
                continue
            }

            if (Test-Path -LiteralPath $targetPath) {
                throw "Destination already exists: $targetPath"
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

            # Rename the original aside first so the junction can be created, and so a
            # failure can be rolled back without losing the folder.
            $backupPath = "$sourcePath.migrating-$RunId"
            Write-DefenderLog -Component 'UserDataMigration' -Message ('开始暂存原目录：source={0} backup={1}' -f $sourcePath, $backupPath)
            Move-Item -LiteralPath $sourcePath -Destination $backupPath -ErrorAction Stop
            $linkOutput = & cmd.exe /c mklink /J "$sourcePath" "$targetPath" 2>&1
            $linkExitCode = $LASTEXITCODE
            Write-DefenderLog -Component 'UserDataMigration' -Message ('目录联接创建命令结束：path={0} target={1} exit={2} output={3}' -f $sourcePath, $targetPath, $linkExitCode, ($linkOutput -join ' '))
            if ($linkExitCode -ne 0) {
                Move-Item -LiteralPath $backupPath -Destination $sourcePath -ErrorAction Stop
                throw "Failed to create the directory junction; rolled back. Output: $linkOutput"
            }
            Remove-Item -LiteralPath $backupPath -Recurse -Force -ErrorAction Stop
            Write-DefenderLog -Component 'UserDataMigration' -Message ('备份目录清理完成：{0}' -f $backupPath)

            $results += New-DefenderResult -Component 'UserDataMigration' -Status 'Success' -Message ("{0}: moved to {1} and a directory junction now points there." -f $item.Label, $targetPath) -Data ([pscustomobject][ordered]@{
                Label = $item.Label; SourcePath = $sourcePath; TargetPath = $targetPath; ByteCount = $byteCount; FileCount = $sourceManifest.Count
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

    $categoryRoot = Ensure-DefenderDirectory -Path (Join-Path $ToolRoot (Join-Path 'quarantine\cleanup' (Join-Path $RunId $Candidate.Category)))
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
    $runRoot = Join-Path $ToolRoot (Join-Path 'quarantine\win11Update' $RunId)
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
    $journalPath = Join-Path $ToolRoot (Join-Path 'quarantine\win11Update' (Join-Path $RunId 'Operation.json'))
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

    $policy = Get-DefenderWin11UpgradePolicy -ToolRoot $ToolRoot -ConfigDirectory $ConfigDirectory
    $targetPath = Get-DefenderWin11UpgradeTargetPath -TestTargetPath $TestTargetPath -UseTestTarget:$UseTestTarget
    $targetState = Test-DefenderWin11UpgradeTarget -TargetPath $targetPath
    return New-DefenderResult -Component 'Win11UpgradeCompatibilityPreflight' -Status 'Preview' -Message 'Windows 11 upgrade compatibility preflight completed without modifying upgrade files.' -Data ([pscustomobject][ordered]@{
        IsAdministrator = Test-DefenderAdministrator
        PolicyEnabled   = $policy.Enabled
        DefaultTimeout  = $policy.DefaultTimeout
        TargetState     = $targetState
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
        [Parameter(Mandatory = $true)][string]$RunId,
        [int]$WaitTimeoutSeconds,
        [string]$ConfigDirectory,
        [string]$TestTargetPath,
        [switch]$UseTestTarget,
        [switch]$TestMode
    )

    $policy = Get-DefenderWin11UpgradePolicy -ToolRoot $ToolRoot -ConfigDirectory $ConfigDirectory
    if (-not $policy.Enabled) {
        return New-DefenderResult -Component 'Win11UpgradeCompatibility' -Status 'Skipped' -Message 'Windows 11 compatibility mode is disabled in policy.' -Data $null
    }
    if ($WaitTimeoutSeconds -le 0) {
        $WaitTimeoutSeconds = $policy.DefaultTimeout
    }
    if (-not $TestMode -and ($WaitTimeoutSeconds -lt $policy.MinimumTimeout -or $WaitTimeoutSeconds -gt $policy.MaximumTimeout)) {
        return New-DefenderResult -Component 'Win11UpgradeCompatibility' -Status 'Failure' -Message "Wait timeout must be between $($policy.MinimumTimeout) and $($policy.MaximumTimeout) seconds." -Data $null
    }

    $targetPath = Get-DefenderWin11UpgradeTargetPath -TestTargetPath $TestTargetPath -UseTestTarget:$UseTestTarget
    Write-DefenderLog -Component 'Win11UpgradeCompatibility' -Message ('等待 Windows 升级目标文件：path={0} timeout={1}s' -f $targetPath, $WaitTimeoutSeconds)
    $waitResult = Wait-DefenderWin11UpgradeTarget -TargetPath $targetPath -TimeoutSeconds $WaitTimeoutSeconds -PollIntervalSeconds $policy.PollInterval
    Write-DefenderLog -Component 'Win11UpgradeCompatibility' -Message ('目标文件等待结束：path={0} found={1} elapsed={2}s' -f $targetPath, $waitResult.Found, $waitResult.ElapsedSeconds)
    if (-not $waitResult.Found) {
        return New-DefenderResult -Component 'Win11UpgradeCompatibility' -Status 'Skipped' -Message 'Timed out before the Windows upgrade target file appeared; no files were changed.' -Data $waitResult
    }

    $targetState = $waitResult.State
    $runRoot = $null
    $backupPath = $null
    $temporaryReplacementPath = $null
    $backupVerified = $false
    $replacementAttempted = $false
    try {
        $runRoot = Get-DefenderWin11UpgradeRunRoot -ToolRoot $ToolRoot -RunId $RunId
        $backupPath = Join-Path $runRoot 'AppraiserRes.dll.original'
        Write-DefenderLog -Component 'Win11UpgradeCompatibility' -Message ('开始备份目标文件：source={0} backup={1}' -f $targetState.TargetPath, $backupPath)
        Copy-Item -LiteralPath $targetState.TargetPath -Destination $backupPath -Force -ErrorAction Stop
        if (Test-DefenderReparsePoint -Path $backupPath) {
            throw 'Backup file became a reparse point.'
        }
        $originalHash = (Get-FileHash -LiteralPath $targetState.TargetPath -Algorithm SHA256).Hash
        $backupHash = (Get-FileHash -LiteralPath $backupPath -Algorithm SHA256).Hash
        if ($originalHash -ne $backupHash) {
            throw 'Backup hash does not match the original upgrade file.'
        }
        Write-DefenderLog -Component 'Win11UpgradeCompatibility' -Message ('备份校验通过：source={0} backup={1}' -f $targetState.TargetPath, $backupPath)
        $backupVerified = $true

        $journal = [pscustomobject][ordered]@{
            RunId             = $RunId
            TargetPath        = $targetState.TargetPath
            BackupPath        = $backupPath
            OriginalHash      = $originalHash
            BackupHash        = $backupHash
            OriginalLength    = $targetState.Length
            OriginalReadOnly  = $targetState.IsReadOnly
            CreatedAt         = (Get-Date).ToString('o')
        }
        $journalPath = Save-DefenderWin11UpgradeJournal -RunRoot $runRoot -Journal $journal
        Write-DefenderLog -Component 'Win11UpgradeCompatibility' -Message ('写入操作日志清单：{0}' -f $journalPath)

        $temporaryReplacementPath = Join-Path (Split-Path -Parent $targetState.TargetPath) ('.defender-compat-' + $RunId + '.tmp')
        Write-DefenderLog -Component 'Win11UpgradeCompatibility' -Message ('创建临时替换文件：{0}' -f $temporaryReplacementPath)
        [System.IO.File]::WriteAllBytes($temporaryReplacementPath, [byte[]]@())
        if (Test-DefenderReparsePoint -Path $temporaryReplacementPath) {
            throw 'Temporary replacement file is a reparse point.'
        }
        $existingTarget = Get-Item -LiteralPath $targetState.TargetPath -Force -ErrorAction Stop
        $existingTarget.IsReadOnly = $false
        $replacementAttempted = $true
        Write-DefenderLog -Component 'Win11UpgradeCompatibility' -Message ('开始替换目标文件：source={0} replacement={1}' -f $temporaryReplacementPath, $targetState.TargetPath)
        Copy-Item -LiteralPath $temporaryReplacementPath -Destination $targetState.TargetPath -Force -ErrorAction Stop
        $replacementTarget = Get-Item -LiteralPath $targetState.TargetPath -Force -ErrorAction Stop
        if ($replacementTarget.PSIsContainer -or (Test-DefenderReparsePoint -Path $targetState.TargetPath) -or $replacementTarget.Length -ne 0) {
            throw 'Replacement verification failed.'
        }
        $replacementTarget.IsReadOnly = $true
        Write-DefenderLog -Component 'Win11UpgradeCompatibility' -Message ('替换文件校验完成：{0}' -f $targetState.TargetPath)

        return New-DefenderResult -Component 'Win11UpgradeCompatibility' -Status 'Success' -Message 'Windows 11 compatibility replacement completed after a verified backup.' -Data ([pscustomobject][ordered]@{
            RunId           = $RunId
            TargetPath      = $targetState.TargetPath
            BackupPath      = $backupPath
            JournalPath     = $journalPath
            WaitedSeconds   = $waitResult.ElapsedSeconds
        })
    }
    catch {
        Write-DefenderLog -Level ERROR -Component 'Win11UpgradeCompatibility' -Message ('兼容文件替换失败：target={0} reason={1}' -f $targetState.TargetPath, $_.Exception.Message)
        $restoreStatus = 'NotRequired'
        if ($backupVerified -and $replacementAttempted) {
            try {
                Restore-DefenderWin11UpgradeFromBackup -TargetPath $targetState.TargetPath -BackupPath $backupPath -OriginalReadOnly $targetState.IsReadOnly -OriginalHash $originalHash
                $restoreStatus = 'RestoredFromBackup'
            }
            catch {
                $restoreStatus = 'RestoreFailed: ' + $_.Exception.Message
                Write-DefenderLog -Level ERROR -Component 'Win11UpgradeCompatibility' -Message ('回滚失败：target={0} reason={1}' -f $targetState.TargetPath, $_.Exception.Message)
            }
        }
        return New-DefenderResult -Component 'Win11UpgradeCompatibility' -Status 'Failure' -Message $_.Exception.Message -Data ([pscustomobject][ordered]@{
            RunId         = $RunId
            TargetPath    = $targetState.TargetPath
            BackupPath    = $backupPath
            RestoreStatus = $restoreStatus
            WaitedSeconds = $waitResult.ElapsedSeconds
        })
    }
    finally {
        if (-not [string]::IsNullOrWhiteSpace($temporaryReplacementPath) -and (Test-Path -LiteralPath $temporaryReplacementPath -PathType Leaf)) {
            Write-DefenderLog -Component 'Win11UpgradeCompatibility' -Message ('清理临时替换文件：{0}' -f $temporaryReplacementPath)
            Remove-Item -LiteralPath $temporaryReplacementPath -Force -ErrorAction SilentlyContinue
        }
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
Set-DefenderClamAVToolRoot -ToolRoot $toolRoot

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
            # 1) refresh every signature database first
            Write-DefenderLog -Component 'CombinedScan' -Message '阶段 1/3：开始更新 ClamAV 病毒库。'
            $results += @(Invoke-DefenderClamAVDatabaseUpdate)
            Write-DefenderLog -Component 'CombinedScan' -Message '阶段 2/3：开始更新 Windows Defender 安全智能。'
            $results += @(Invoke-DefenderSignatureUpdate)
            # 2) Windows Defender first when it is actually usable, otherwise fall back to ClamAV only
            $mpCmdRunPath = Get-DefenderMpCmdRunPath
            $defenderService = $null
            $defenderUsable = $false
            if (-not [string]::IsNullOrWhiteSpace($mpCmdRunPath)) {
                $defenderService = Get-Service -Name 'WinDefend' -ErrorAction SilentlyContinue
                $defenderUsable = ($null -ne $defenderService) -and ($defenderService.Status -eq 'Running')
            }
            if (-not $defenderUsable) {
                Write-DefenderLog -Level WARN -Component 'CombinedScan' -Message ('Windows Defender 不可用，跳过 Defender 扫描并回退到 ClamAV：path={0} service={1}' -f $mpCmdRunPath, $(if ($null -eq $defenderService) { 'not found' } else { $defenderService.Status }))
                $results += New-DefenderResult -Component 'DefenderScan' -Status 'Skipped' -Message 'Windows Defender (MpCmdRun.exe / WinDefend) is not usable on this system, so the combined scan falls back to ClamAV only.' -Data ([pscustomobject][ordered]@{
                    MpCmdRunPath    = Get-DefenderRedactedPath -Path $mpCmdRunPath
                    DefenderService = if ($null -eq $defenderService) { 'WinDefend service not found' } else { [string]$defenderService.Status }
                })
            }
            else {
                Write-DefenderLog -Component 'CombinedScan' -Message '阶段 2/3：开始 Windows Defender 扫描。'
                $results += Invoke-DefenderAntivirusScan -ScanLevel $ScanLevel -CustomPath $CustomPath -SkipSignatureUpdate
            }
            # 3) ClamAV scan
            Write-DefenderLog -Component 'CombinedScan' -Message '阶段 3/3：开始 ClamAV 扫描。'
            $results += Invoke-DefenderClamAVScan -CustomPath $CustomPath -SkipDatabaseUpdate
        }
        'RootkitDetect' {
            $results += Invoke-DefenderRootkitDetection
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
            $scanEntries = @(Get-DefenderSoftwareDirectoryScan)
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
            $results += Invoke-DefenderWin11UpgradeCompatibility -ToolRoot $toolRoot -RunId $runId -WaitTimeoutSeconds $WaitTimeoutSeconds -ConfigDirectory $ConfigDirectory
        }
        'RevertWin11UpgradeCompatibility' {
            Assert-DefenderApplyAuthorization -ExpectedPhrase 'RESTORE-WIN11-APPRAISER'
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
            Write-DefenderLog -Component 'UpdateDefinitions' -Message '开始更新 ClamAV 病毒库。'
            $results += @(Invoke-DefenderClamAVDatabaseUpdate)
            Write-DefenderLog -Component 'UpdateDefinitions' -Message '开始更新 Windows Defender 安全智能。'
            $results += @(Invoke-DefenderSignatureUpdate)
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

Write-DefenderLog -Component 'Main' -Message ('任务结束；日志文件：{0}' -f (Join-Path $toolRoot ('loggers\run-{0}.log' -f $runId)))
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

