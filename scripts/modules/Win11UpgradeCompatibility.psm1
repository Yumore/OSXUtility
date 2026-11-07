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

Export-ModuleMember -Function Get-DefenderWin11UpgradePolicy, Get-DefenderWin11UpgradeTargetPath, Test-DefenderWin11UpgradeTarget, Wait-DefenderWin11UpgradeTarget, Get-DefenderWin11UpgradePreflight, Invoke-DefenderWin11UpgradeCompatibility, Invoke-DefenderWin11UpgradeRevert
