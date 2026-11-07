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

Export-ModuleMember -Function Get-DefenderCleanupRoots, Get-DefenderCleanupCandidates, Get-DefenderCleanupSummary, Test-DefenderCleanupReadiness, Get-DefenderCleanupQuarantinePath, Invoke-DefenderSafeCleanup
