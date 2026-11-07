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

Export-ModuleMember -Function ConvertTo-DefenderSafeName, Get-DefenderMigrationQuarantinePath, Invoke-DefenderPortableMigration, Invoke-DefenderApprovedMigrations, Get-DefenderUserDataTargets, Invoke-DefenderUserDataMigration
