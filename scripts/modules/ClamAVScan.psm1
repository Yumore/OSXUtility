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

Export-ModuleMember -Function Set-DefenderClamAVToolRoot, Get-DefenderClamAVScannerPath, Get-DefenderClamAVDatabasePath, Test-DefenderClamAVDatabaseReady, Get-DefenderClamAVLocalScanStatus, Get-DefenderClamAVScanArguments, ConvertFrom-DefenderClamAVOutput, Invoke-DefenderClamAVScan, Get-DefenderClamAVFreshclamPath, Get-DefenderClamAVConfigPath, Invoke-DefenderClamAVDatabaseUpdate, Invoke-DefenderClamAVRuntimeUpdate
