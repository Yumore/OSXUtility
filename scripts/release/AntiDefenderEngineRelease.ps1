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

    [switch]$SkipSignatureUpdate,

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

$script:Utf8Encoding = New-Object System.Text.UTF8Encoding($false)
try { [Console]::OutputEncoding = $script:Utf8Encoding } catch { }
try { $OutputEncoding = $script:Utf8Encoding } catch { }

$toolRoot = if (-not [string]::IsNullOrWhiteSpace($env:ANTI_DEFENDER_PROJECT_ROOT)) {
    [IO.Path]::GetFullPath($env:ANTI_DEFENDER_PROJECT_ROOT)
} else {
    [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
}
$cliPath = Join-Path $toolRoot 'antidefender-cli.exe'
if (-not (Test-Path -LiteralPath $cliPath -PathType Leaf)) {
    [Console]::Error.WriteLine("Rust CLI not found: $cliPath. Build AntiDefender before using this compatibility entry.")
    exit 2
}

$legacyModes = @(
    'Audit', 'Scan', 'ClamScan', 'CombinedScan', 'HighResourceProcessCheck',
    'RootkitDetect', 'DefenderManage', 'PrepareMigration', 'ApplyMigration',
    'SoftwareMove', 'DataMigration', 'Clean', 'PrepareWin11Upgrade',
    'ApplyWin11UpgradeCompatibility', 'RevertWin11UpgradeCompatibility',
    'UpdateDefinitions', 'PrepareReleaseAssets', 'RegisterAutoUpdate',
    'UnregisterAutoUpdate'
)
$canonicalMode = $legacyModes | Where-Object {
    [string]::Equals($_, $Mode, [System.StringComparison]::OrdinalIgnoreCase)
} | Select-Object -First 1
if ([string]::IsNullOrEmpty($canonicalMode)) {
    [Console]::Error.WriteLine("Unsupported legacy Mode: $Mode")
    exit 2
}

$nativeArguments = [System.Collections.Generic.List[string]]::new()
$nativeArguments.Add("-Mode=$canonicalMode")
$powerShellCommonParameters = @(
    'Verbose', 'Debug', 'ErrorAction', 'WarningAction', 'InformationAction', 'ProgressAction',
    'ErrorVariable', 'WarningVariable', 'InformationVariable', 'OutVariable', 'OutBuffer',
    'PipelineVariable'
)
foreach ($entry in $PSBoundParameters.GetEnumerator()) {
    if ([string]::Equals($entry.Key, 'Mode', [System.StringComparison]::OrdinalIgnoreCase)) {
        continue
    }
    if ($powerShellCommonParameters -contains $entry.Key) {
        continue
    }
    if ($entry.Value -is [System.Management.Automation.SwitchParameter]) {
        if ($entry.Value.IsPresent) {
            $nativeArguments.Add("-$($entry.Key)")
        }
        continue
    }
    $value = if ($null -eq $entry.Value) {
        ''
    } elseif ($entry.Value -is [System.IFormattable]) {
        $entry.Value.ToString($null, [System.Globalization.CultureInfo]::InvariantCulture)
    } else {
        [string]$entry.Value
    }
    $nativeArguments.Add("-$($entry.Key)=$value")
}

$nativeArgumentArray = $nativeArguments.ToArray()
try {
    & $cliPath @nativeArgumentArray
    $cliExitCode = $LASTEXITCODE
} catch {
    [Console]::Error.WriteLine("Unable to start Rust CLI: $($_.Exception.Message)")
    exit 2
}
if ($null -eq $cliExitCode) {
    [Console]::Error.WriteLine('Rust CLI did not return an exit code.')
    exit 2
}
exit [int]$cliExitCode
