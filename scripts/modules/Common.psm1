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

Export-ModuleMember -Function Resolve-DefenderPath, Get-ComparableDefenderPath, Test-DefenderPathWithinRoot, Test-DefenderProtectedPath, Test-DefenderReparsePoint, Test-DefenderTreeHasReparsePoint, Get-DefenderSafeFiles, Ensure-DefenderDirectory, New-DefenderRunId, New-DefenderResult, Test-DefenderAdministrator, Get-DefenderWindowsVersion, Get-DefenderAvailableBytes, Get-DefenderDirectoryByteCount, Get-DefenderFileManifest, Test-DefenderFileManifestMatch, Get-DefenderRedactedPath, Get-DefenderConfiguration
