if ($PSVersionTable.PSEdition -ne 'Core' -or $PSVersionTable.PSVersion.Major -lt 7) {
    throw 'Defender maintenance checks must run in PowerShell 7.'
}

$toolRoot = Split-Path -Parent $PSScriptRoot
$moduleRoot = Join-Path $toolRoot 'scripts\modules'
Import-Module -Name (Join-Path $moduleRoot 'Logging.psm1') -Force
Import-Module -Name (Join-Path $moduleRoot 'Common.psm1') -Force
Import-Module -Name (Join-Path $moduleRoot 'DefenderScan.psm1') -Force
Import-Module -Name (Join-Path $moduleRoot 'DefenderCommand.psm1') -Force
Import-Module -Name (Join-Path $moduleRoot 'ClamAVScan.psm1') -Force
Import-Module -Name (Join-Path $moduleRoot 'CombinedScanFlow.psm1') -Force
Import-Module -Name (Join-Path $moduleRoot 'RootkitDetect.psm1') -Force
Import-Module -Name (Join-Path $moduleRoot 'MigrationAudit.psm1') -Force
Import-Module -Name (Join-Path $moduleRoot 'MigrationApply.psm1') -Force
Import-Module -Name (Join-Path $moduleRoot 'SafeCleanup.psm1') -Force
Import-Module -Name (Join-Path $moduleRoot 'Win11UpgradeCompatibility.psm1') -Force
$processManagementUiModule = Import-Module -Name (Join-Path $moduleRoot 'ProcessManagementUi.psm1') -Function Show-DefenderProcessManagementDialog -PassThru -Force

Describe 'Defender maintenance path safety' {
    It 'recognizes child paths without accepting prefix collisions' {
        (Test-DefenderPathWithinRoot -Candidate 'C:\Windows\Temp' -Root 'C:\Windows') | Should Be $true
        (Test-DefenderPathWithinRoot -Candidate 'C:\Windows.old' -Root 'C:\Windows') | Should Be $false
    }

    It 'protects system installation roots from migration' {
        (Test-DefenderProtectedPath -Path (Join-Path $env:windir 'Temp')) | Should Be $true
    }
}

Describe 'Defender maintenance manifests' {
    It 'detects matching and changed copied files' {
        $source = Join-Path $env:TEMP ('DefenderManifestSource-' + [guid]::NewGuid().ToString('N'))
        $target = Join-Path $env:TEMP ('DefenderManifestTarget-' + [guid]::NewGuid().ToString('N'))
        try {
            New-Item -ItemType Directory -Path $source, $target -Force | Out-Null
            'safe content' | Set-Content -LiteralPath (Join-Path $source 'data.txt') -Encoding UTF8
            Copy-Item -LiteralPath (Join-Path $source 'data.txt') -Destination (Join-Path $target 'data.txt')
            $sourceManifest = @(Get-DefenderFileManifest -RootPath $source)
            $targetManifest = @(Get-DefenderFileManifest -RootPath $target)
            (Test-DefenderFileManifestMatch -Expected $sourceManifest -Actual $targetManifest) | Should Be $true
            'changed content' | Set-Content -LiteralPath (Join-Path $target 'data.txt') -Encoding UTF8
            $changedTargetManifest = @(Get-DefenderFileManifest -RootPath $target)
            (Test-DefenderFileManifestMatch -Expected $sourceManifest -Actual $changedTargetManifest) | Should Be $false
        }
        finally {
            Remove-Item -LiteralPath $source, $target -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

Describe 'Defender maintenance migration audit' {
    It 'rejects source folders in protected locations before any copy' {
        $configRoot = Join-Path $env:TEMP ('DefenderConfig-' + [guid]::NewGuid().ToString('N'))
        try {
            New-Item -ItemType Directory -Path $configRoot -Force | Out-Null
            @'
{
  "schemaVersion": 1,
  "candidates": [
    {
      "name": "ProtectedCandidate",
      "sourcePath": "C:\\Windows\\Temp",
      "targetPath": "D:\\MigratedApps\\ProtectedCandidate"
    }
  ],
  "manualReinstallAcknowledgements": []
}
'@ | Set-Content -LiteralPath (Join-Path $configRoot 'MigrationAllowlist.json') -Encoding UTF8
            $candidates = @(Get-DefenderPortableCandidates -ToolRoot $toolRoot -ConfigDirectory $configRoot)
            $candidates.Count | Should Be 1
            $candidates[0].Status | Should Be 'Excluded'
        }
        finally {
            Remove-Item -LiteralPath $configRoot -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

Describe 'Defender maintenance approved portable migration' {
    It 'copies a temporary C drive candidate, verifies it, and quarantines the source on D' {
        $source = Join-Path $env:LOCALAPPDATA ('DefenderMigrationSource-' + [guid]::NewGuid().ToString('N'))
        $configRoot = Join-Path $env:LOCALAPPDATA ('DefenderMigrationConfig-' + [guid]::NewGuid().ToString('N'))
        $target = 'D:\DefenderMigrationTarget-' + [guid]::NewGuid().ToString('N')
        $runId = 'test-' + [guid]::NewGuid().ToString('N')
        $quarantineRunRoot = Join-Path $toolRoot (Join-Path 'runtimes\quarantine\migration' $runId)
        try {
            New-Item -ItemType Directory -Path $source, $configRoot -Force | Out-Null
            'temporary migration content' | Set-Content -LiteralPath (Join-Path $source 'data.txt') -Encoding UTF8
            [pscustomobject]@{
                schemaVersion = 1
                candidates = @([pscustomobject]@{
                    name = 'TestPortableCandidate'
                    sourcePath = $source
                    targetPath = $target
                })
                manualReinstallAcknowledgements = @()
            } | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $configRoot 'MigrationAllowlist.json') -Encoding UTF8

            $migrationResults = @(Invoke-DefenderApprovedMigrations -ToolRoot $toolRoot -RunId $runId -ConfigDirectory $configRoot)
            $migrationResults.Count | Should Be 1
            $migrationResults[0].Status | Should Be 'Success'
            (Test-Path -LiteralPath (Join-Path $target 'data.txt') -PathType Leaf) | Should Be $true
            (Test-Path -LiteralPath $migrationResults[0].Data.QuarantinePath -PathType Container) | Should Be $true
            (Test-Path -LiteralPath $source) | Should Be $false
        }
        finally {
            Remove-Item -LiteralPath $source, $configRoot, $target, $quarantineRunRoot -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

Describe 'Defender maintenance cleanup preview' {
    It 'lists only files older than the configured retention period' {
        $cleanupRoot = Join-Path $env:LOCALAPPDATA ('DefenderCleanup-' + [guid]::NewGuid().ToString('N'))
        try {
            New-Item -ItemType Directory -Path $cleanupRoot -Force | Out-Null
            $oldFile = Join-Path $cleanupRoot 'old.tmp'
            $recentFile = Join-Path $cleanupRoot 'recent.tmp'
            'old' | Set-Content -LiteralPath $oldFile -Encoding UTF8
            'recent' | Set-Content -LiteralPath $recentFile -Encoding UTF8
            (Get-Item -LiteralPath $oldFile).LastWriteTime = (Get-Date).AddDays(-8)
            $roots = @([pscustomobject]@{ Category = 'UserTemp'; Path = $cleanupRoot })
            $candidates = @(Get-DefenderCleanupCandidates -ToolRoot $toolRoot -CandidateRoots $roots)
            $candidates.Count | Should Be 1
            $candidates[0].Path | Should Be $oldFile
        }
        finally {
            Remove-Item -LiteralPath $cleanupRoot -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

Describe 'Windows 11 upgrade compatibility safety' {
    It 'keeps compatibility mode disabled by default' {
        $policy = Get-DefenderWin11UpgradePolicy -ToolRoot $toolRoot
        $policy.Enabled | Should Be $false
    }

    It 'times out immediately without creating an upgrade target' {
        $target = Join-Path $env:LOCALAPPDATA ('DefenderUpgradeMissing-' + [guid]::NewGuid().ToString('N') + '\AppraiserRes.dll')
        $wait = Wait-DefenderWin11UpgradeTarget -TargetPath $target -TimeoutSeconds 0 -PollIntervalSeconds 1
        $wait.Found | Should Be $false
        (Test-Path -LiteralPath $target) | Should Be $false
    }

    It 'previews the current registry compatibility state without applying it' {
        $preflight = Get-DefenderWin11UpgradePreflight -ToolRoot $toolRoot
        $preflight.Status | Should Be 'Preview'
        $preflight.Data.RegistryPath | Should Be 'HKLM\SYSTEM\Setup\MoSetup'
        $preflight.Data.ValueName | Should Be 'AllowUpgradesWithUnsupportedTPMOrCPU'
    }

    It 'rejects an invalid compatibility run ID before any write' {
        $applyResult = Invoke-DefenderWin11UpgradeCompatibility -ToolRoot $toolRoot -RunId '..\invalid'
        $applyResult.Status | Should Be 'Failure'
        $applyResult.Message | Should Match 'invalid characters'

        $revertResult = Invoke-DefenderWin11UpgradeRevert -ToolRoot $toolRoot -RunId '..\invalid'
        $revertResult.Status | Should Be 'Failure'
        $revertResult.Message | Should Match 'invalid characters'
    }
}

Describe 'Defender scan command construction' {
    It 'maps documented scan type values' {
        (ConvertTo-DefenderScanType -ScanLevel 'Default') | Should Be '0'
        (ConvertTo-DefenderScanType -ScanLevel 'Quick') | Should Be '1'
        (ConvertTo-DefenderScanType -ScanLevel 'Full') | Should Be '2'
        (ConvertTo-DefenderScanType -ScanLevel 'Custom') | Should Be '3'
    }

    It 'describes documented scan exit codes' {
        (Get-DefenderScanExitDescription -ExitCode 0) | Should Be 'No malware was found, or malware was found and successfully remediated.'
        (Get-DefenderScanExitDescription -ExitCode 2) | Should Be 'Malware was found but not remediated, a user action is required to finish remediation, or the scan errored.'
    }

    It 'builds a full scan with throttle, timeout, and HRESULT' {
        $scanArgs = Get-DefenderScanArguments -ScanLevel 'Full' -CpuThrottling 30 -TimeoutDays 5 -ReturnHR
        ($scanArgs -join '|') | Should Be '-Scan|-ScanType|2|-CpuThrottling|30|-Timeout|5|-ReturnHR'
    }

    It 'builds a custom scan with boot sector and no remediation' {
        $scanArgs = Get-DefenderScanArguments -ScanLevel 'Custom' -CustomPath 'C:\Windows\Temp' -BootSectorScan -DisableRemediation
        ($scanArgs -join '|') | Should Be '-Scan|-ScanType|3|-File|C:\Windows\Temp|-BootSectorScan|-DisableRemediation'
    }

    It 'builds signature update sources' {
        ((Get-DefenderSignatureUpdateArguments -Source 'Default') -join '|') | Should Be '-SignatureUpdate'
        ((Get-DefenderSignatureUpdateArguments -Source 'UNC') -join '|') | Should Be '-SignatureUpdate|-UNC'
        ((Get-DefenderSignatureUpdateArguments -Source 'UNC' -UncPath '\\server\share') -join '|') | Should Be '-SignatureUpdate|-UNC|\\server\share'
        ((Get-DefenderSignatureUpdateArguments -Source 'MMPC') -join '|') | Should Be '-SignatureUpdate|-MMPC'
    }
}

Describe 'Combined scan local database readiness' {
    It 'does not create a missing local database directory during preflight' {
        $root = Join-Path $env:TEMP ('AntiDefenderClamPreflight-' + [guid]::NewGuid().ToString('N'))
        $databasePath = Join-Path $root 'databases\clamAv\current'
        try {
            New-Item -ItemType Directory -Path $root -Force | Out-Null
            $status = Get-DefenderClamAVLocalScanStatus -ToolRoot $root
            $status.IsReady | Should Be $false
            $status.DatabaseReady | Should Be $false
            (Test-Path -LiteralPath $databasePath) | Should Be $false

            New-Item -ItemType Directory -Path $databasePath -Force | Out-Null
            'synthetic signature marker' | Set-Content -LiteralPath (Join-Path $databasePath 'main.cvd') -Encoding ASCII
            $status = Get-DefenderClamAVLocalScanStatus -ToolRoot $root
            $status.DatabaseReady | Should Be $true
        }
        finally { Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue }
    }
}

Describe 'Combined scan decision policy' {
    It 'allows a local scan only when the local ClamAV scanner and signatures are ready' {
        (Get-DefenderCombinedScanDecision -UpdatePolicy LocalScan -LocalScanReady $true).Decision | Should Be 'LocalScan'
        (Get-DefenderCombinedScanDecision -UpdatePolicy LocalScan -LocalScanReady $false).Decision | Should Be 'Failure'
    }

    It 'uses refreshed assets after successful updates' {
        $updates = @([pscustomobject]@{ Status = 'Success' }, [pscustomobject]@{ Status = 'Success' })
        $decision = Get-DefenderCombinedScanDecision -UpdatePolicy UpdateThenScan -LocalScanReady $true -UpdateResults $updates
        $decision.Decision | Should Be 'UpdatedScan'
        $decision.Status | Should Be 'Success'
    }

    It 'falls back to the local database after update failures when it remains usable' {
        $updates = @([pscustomobject]@{ Status = 'Failure' }, [pscustomobject]@{ Status = 'Success' })
        $decision = Get-DefenderCombinedScanDecision -UpdatePolicy UpdateThenScan -LocalScanReady $true -UpdateResults $updates
        $decision.Decision | Should Be 'FallbackScan'
        $decision.Status | Should Be 'Partial'
        $decision.FailedUpdates.Count | Should Be 1
    }

    It 'stops when updates fail and no usable local database remains' {
        $updates = @([pscustomobject]@{ Status = 'Failure' })
        $decision = Get-DefenderCombinedScanDecision -UpdatePolicy UpdateThenScan -LocalScanReady $false -UpdateResults $updates
        $decision.Decision | Should Be 'Failure'
        $decision.Status | Should Be 'Failure'
    }
}

Describe 'Defender management command construction' {
    It 'classifies write commands' {
        (Test-DefenderManagementCommandIsWrite -Command 'EnableAntivirus') | Should Be $true
        (Test-DefenderManagementCommandIsWrite -Command 'CheckExclusion') | Should Be $false
    }

    It 'builds read-only MpCmdRun commands' {
        ((New-DefenderManagementArguments -Command 'CheckExclusion' -TargetPath 'C:\Windows\Temp') -join '|') | Should Be '-CheckExclusion|-Path|C:\Windows\Temp'
        ((New-DefenderManagementArguments -Command 'ValidateMapsConnection') -join '|') | Should Be '-ValidateMapsConnection'
        ((New-DefenderManagementArguments -Command 'ListDynamicSignatures') -join '|') | Should Be '-ListAllDynamicSignatures'
        ((New-DefenderManagementArguments -Command 'ListCustomAsr') -join '|') | Should Be '-ListCustomASR'
        ((New-DefenderManagementArguments -Command 'DisplayEcsConnection') -join '|') | Should Be '-DisplayECSConnection'
        ((New-DefenderManagementArguments -Command 'ListQuarantine') -join '|') | Should Be '-Restore|-ListAll'
        ((New-DefenderManagementArguments -Command 'Osca') -join '|') | Should Be '-OSCA'
    }

    It 'builds restore and definition commands' {
        ((New-DefenderManagementArguments -Command 'RestoreQuarantine' -ThreatName 'Trojan:Win32/Test') -join '|') | Should Be '-Restore|-Name|Trojan:Win32/Test'
        ((New-DefenderManagementArguments -Command 'RestoreQuarantine' -ThreatName 'Trojan:Win32/Test' -RestoreAll) -join '|') | Should Be '-Restore|-Name|Trojan:Win32/Test|-All'
        ((New-DefenderManagementArguments -Command 'RestoreQuarantine' -TargetPath 'C:\quarantine\file.exe') -join '|') | Should Be '-Restore|-FilePath|C:\quarantine\file.exe'
        ((New-DefenderManagementArguments -Command 'RemoveDefinitions' -DefinitionAction 'All') -join '|') | Should Be '-RemoveDefinitions|-All'
        ((New-DefenderManagementArguments -Command 'RemoveDefinitions' -DefinitionAction 'Engine') -join '|') | Should Be '-RemoveDefinitions|-Engine'
        ((New-DefenderManagementArguments -Command 'EnableAntivirus') -join '|') | Should Be '-WdEnable'
    }

    It 'validates required and conflicting selectors' {
        foreach ($arguments in @(
                @{ Command = 'CheckExclusion' },
                @{ Command = 'RestoreQuarantine' },
                @{ Command = 'RestoreQuarantine'; ThreatName = 'x'; TargetPath = 'C:\x' })) {
            $didThrow = $false
            try { New-DefenderManagementArguments @arguments | Out-Null }
            catch { $didThrow = $true }
            $didThrow | Should Be $true
        }
    }
}

Describe 'ClamAV scan argument and output construction' {
    It 'builds a recursive full scan of the users directory' {
        $scanArgs = Get-DefenderClamAVScanArguments -ScanLevel 'Full' -DatabasePath 'C:\ClamAV\database'
        ($scanArgs -join '|') | Should Be ('-r|--database=C:\ClamAV\database|' + (Join-Path $env:SystemDrive 'Users'))
    }

    It 'builds a recursive custom scan' {
        $scanArgs = Get-DefenderClamAVScanArguments -ScanLevel 'Custom' -CustomPath 'C:\Downloads'
        ($scanArgs -join '|') | Should Be '-r|C:\Downloads'
    }

    It 'parses clamscan output and exit codes' {
        $output = @'
C:\test\eicar.com: Win.Test.EICAR_HDB-1 FOUND

----------- SCAN SUMMARY -----------
Known viruses: 8634237
Engine version: 0.103.11
Scanned directories: 2
Scanned files: 10
Infected files: 1
'@
        $summary = ConvertFrom-DefenderClamAVOutput -ExitCode 1 -Output $output
        $summary.InfectedFiles | Should Be 1
        $summary.ScannedFiles | Should Be 10
        $summary.KnownViruses | Should Be 8634237
        $summary.EngineVersion | Should Be '0.103.11'
        $summary.Threats.Count | Should Be 1
        $summary.Threats[0].Path | Should Be 'C:\test\eicar.com'
        $summary.Threats[0].Virus | Should Be 'Win.Test.EICAR_HDB-1'
    }

    It 'reports zero threats on a clean exit' {
        $summary = ConvertFrom-DefenderClamAVOutput -ExitCode 0 -Output ("----------- SCAN SUMMARY -----------" + [Environment]::NewLine + "Scanned files: 3" + [Environment]::NewLine + "Infected files: 0")
        $summary.InfectedFiles | Should Be 0
        $summary.ScannedFiles | Should Be 3
        $summary.Threats.Count | Should Be 0
    }
}

Describe 'Rootkit detection predicates' {
    It 'flags suspicious service and startup paths' {
        (Test-DefenderSuspiciousPath -Path 'C:\Windows\Temp\evil.exe') | Should Be $true
        (Test-DefenderSuspiciousPath -Path 'C:\Program Files\App\app.exe') | Should Be $false
        (Test-DefenderSuspiciousStartupValue -Value 'C:\Users\me\AppData\Local\Temp\x.tmp') | Should Be $true
        (Test-DefenderSuspiciousStartupValue -Value 'C:\Program Files\App\app.exe') | Should Be $false
    }

    It 'flags hosts hijack lines but not local or comment entries' {
        (Test-DefenderHostsHijackLine -Line '192.168.1.100 google.com') | Should Be $true
        (Test-DefenderHostsHijackLine -Line '127.0.0.1 google.com') | Should Be $false
        (Test-DefenderHostsHijackLine -Line '# 127.0.0.1 example.com') | Should Be $false
        (Test-DefenderHostsHijackLine -Line '') | Should Be $false
    }

    It 'flags suspicious driver names' {
        (Test-DefenderSuspiciousDriverName -Name 'stealth.sys') | Should Be $true
        (Test-DefenderSuspiciousDriverName -Name 'hookdriver.sys') | Should Be $true
        (Test-DefenderSuspiciousDriverName -Name 'disk.sys') | Should Be $false
    }
}

Describe 'Process manager process-name search normalization' {
    It 'matches executable names with the exe suffix and path' {
        $normalized = & $processManagementUiModule {
            param($keyword)
            ConvertTo-DefenderProcessManagerNameSearchKeyword -Keyword $keyword
        } 'C:\Tools\pwsh.EXE'
        $normalized | Should Be 'pwsh'
        ([string]'pwsh').IndexOf($normalized, [StringComparison]::OrdinalIgnoreCase) | Should Be 0
    }

    It 'keeps non-executable resource names unchanged' {
        $normalized = & $processManagementUiModule {
            param($keyword)
            ConvertTo-DefenderProcessManagerNameSearchKeyword -Keyword $keyword
        } 'kernel32.dll'
        $normalized | Should Be 'kernel32.dll'
    }
}
