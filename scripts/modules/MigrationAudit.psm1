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

Export-ModuleMember -Function Get-DefenderConfigurationArrayProperty, Get-DefenderInstalledApplications, Get-DefenderPortableCandidates, Get-DefenderMigrationAudit, Get-DefenderMigrationPreflight, Get-DefenderSoftwareDirectoryScan
