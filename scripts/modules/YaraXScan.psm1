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

Export-ModuleMember -Function Set-DefenderYaraXToolRoot, Get-DefenderYaraXScannerPath, Get-DefenderYaraXLocalScanStatus, Invoke-DefenderYaraXRuntimeUpdate, Invoke-DefenderYaraXRulesUpdate, Invoke-DefenderYaraXScan, ConvertFrom-DefenderYaraXOutput
