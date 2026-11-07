Set-StrictMode -Version Latest

function Get-AntiDefenderPowerShellArchitecture {
    $architecture = [string]$env:PROCESSOR_ARCHITECTURE
    if (-not [string]::IsNullOrWhiteSpace($env:PROCESSOR_ARCHITEW6432)) {
        $architecture = [string]$env:PROCESSOR_ARCHITEW6432
    }

    switch -Regex ($architecture) {
        '(?i)^AMD64$' { return 'x64' }
        '(?i)^ARM64$' { return 'arm64' }
        default { throw "当前设备架构不受随包 PowerShell 运行时支持：$architecture" }
    }
}

function Test-AntiDefenderPowerShellHost {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [version]$MinimumVersion = [version]'7.0',
        [version]$ExactVersion
    )

    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return $false }
    $probePath = Join-Path ([IO.Path]::GetTempPath()) ('AntiDefenderPowerShell{0}.txt' -f [guid]::NewGuid().ToString('N'))
    try {
        $process = Start-Process -FilePath $Path -ArgumentList @('-NoLogo', '-NoProfile', '-NonInteractive', '-Command', '[Console]::Write(($PSVersionTable.PSEdition + ''|'' + $PSVersionTable.PSVersion.ToString()))') -WindowStyle Hidden -Wait -PassThru -RedirectStandardOutput $probePath -ErrorAction Stop
        if ($process.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $probePath -PathType Leaf)) { return $false }
        $parts = (Get-Content -LiteralPath $probePath -Raw).Trim() -split '\|', 2
        if ($parts.Count -ne 2) { return $false }
        if ($parts[0] -ne 'Core') { return $false }
        if ($PSBoundParameters.ContainsKey('ExactVersion')) { return ([version]$parts[1] -eq $ExactVersion) }
        return ([version]$parts[1] -ge $MinimumVersion)
    }
    catch { return $false }
    finally { Remove-Item -LiteralPath $probePath -Force -ErrorAction SilentlyContinue }
}

function Get-AntiDefenderPowerShellPath {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [version]$MinimumVersion = [version]'7.0',
        [switch]$InstalledOnly
    )

    $runtimeRoot = Join-Path $ToolRoot 'runtimes\powershell'
    $installedPowerShell7Candidates = @()
    foreach ($programFilesRoot in @($env:ProgramW6432, $env:ProgramFiles, ${env:ProgramFiles(x86)})) {
        if ([string]::IsNullOrWhiteSpace($programFilesRoot)) { continue }
        $installedPowerShell7Candidates += Join-Path $programFilesRoot 'PowerShell\7\pwsh.exe'
    }
    $installedPwshCommands = @(Get-Command -Name 'pwsh.exe' -All -ErrorAction SilentlyContinue)
    foreach ($installedPwsh in $installedPwshCommands) {
        if (-not [string]::IsNullOrWhiteSpace($installedPwsh.Source)) { $installedPowerShell7Candidates += $installedPwsh.Source }
    }
    $runtimePathPrefix = [IO.Path]::GetFullPath($runtimeRoot).TrimEnd('\') + '\'
    $minimumPowerShell7Version = if ($MinimumVersion -gt [version]'7.0') { $MinimumVersion } else { [version]'7.0' }
    foreach ($installedCandidate in @($installedPowerShell7Candidates | Select-Object -Unique)) {
        if (-not (Test-Path -LiteralPath $installedCandidate -PathType Leaf)) { continue }
        $installedPath = [IO.Path]::GetFullPath($installedCandidate)
        if ($installedPath.StartsWith($runtimePathPrefix, [StringComparison]::OrdinalIgnoreCase)) { continue }
        if (Test-AntiDefenderPowerShellHost -Path $installedPath -MinimumVersion $minimumPowerShell7Version) { return $installedPath }
    }
    if ($InstalledOnly) { return $null }

    if (Test-Path -LiteralPath $runtimeRoot -PathType Container) {
        $directCandidate = Join-Path $runtimeRoot 'pwsh.exe'
        if (Test-AntiDefenderPowerShellHost -Path $directCandidate -MinimumVersion $minimumPowerShell7Version) { return $directCandidate }
        $runtimeDirectories = @(Get-ChildItem -LiteralPath $runtimeRoot -Directory -ErrorAction SilentlyContinue | Where-Object { $_.Name -match '^\d+\.\d+' } | Sort-Object { [version]$_.Name } -Descending)
        foreach ($runtimeDirectory in $runtimeDirectories) {
            $candidate = Join-Path $runtimeDirectory.FullName 'pwsh.exe'
            if (Test-AntiDefenderPowerShellHost -Path $candidate -MinimumVersion $minimumPowerShell7Version) { return $candidate }
        }
    }

    return $null
}

function Get-AntiDefenderPowerShellRuntime {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ToolRoot)

    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $architecture = Get-AntiDefenderPowerShellArchitecture
    $releaseUri = 'https://api.github.com/repos/PowerShell/PowerShell/releases/latest'
    $headers = @{ 'User-Agent' = 'AntiDefender'; 'Accept' = 'application/vnd.github+json' }
    $release = Invoke-RestMethod -Uri $releaseUri -Headers $headers -UseBasicParsing -ErrorAction Stop
    if ($release.prerelease -or $release.tag_name -notmatch '^v(?<version>\d+\.\d+\.\d+)$') {
        throw "GitHub 返回的 PowerShell 最新版本不是正式稳定版本：$($release.tag_name)"
    }
    $version = $Matches.version
    $assetName = 'PowerShell-{0}-win-{1}.zip' -f $version, $architecture
    $zipAsset = @($release.assets | Where-Object { $_.name -ceq $assetName } | Select-Object -First 1)
    $hashAsset = @($release.assets | Where-Object { $_.name -ceq 'hashes.sha256' } | Select-Object -First 1)
    if ($zipAsset.Count -ne 1 -or $hashAsset.Count -ne 1) { throw "PowerShell $version 正式发布缺少运行包或官方 SHA-256 清单：$assetName" }

    $runtimeRoot = Join-Path $ToolRoot 'runtimes\powershell'
    $downloadRoot = Join-Path $ToolRoot 'downloads'
    $stageRoot = Join-Path $downloadRoot ('PowerShellStaging-{0}-{1}' -f $version, [guid]::NewGuid().ToString('N'))
    $destination = $runtimeRoot
    New-Item -ItemType Directory -Path $downloadRoot -Force | Out-Null
    $zipPath = Join-Path $downloadRoot $assetName
    $hashPath = Join-Path $downloadRoot 'hashes.sha256'
    Invoke-WebRequest -Uri $hashAsset.browser_download_url -OutFile $hashPath -UseBasicParsing -Headers @{ 'User-Agent' = 'AntiDefender' } -ErrorAction Stop

    $hashText = [IO.File]::ReadAllText($hashPath)
    $escapedName = [regex]::Escape($assetName)
    $match = [regex]::Match($hashText, '(?im)^\s*(?<hash>[0-9a-f]{64})\s+\*?' + $escapedName + '\s*$')
    if (-not $match.Success) { throw "官方 SHA-256 清单中没有 $assetName。" }
    $expectedHash = $match.Groups['hash'].Value.ToUpperInvariant()
    $archiveIsCurrent = $false
    if (Test-Path -LiteralPath $zipPath -PathType Leaf) {
        $cachedHash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToUpperInvariant()
        $archiveIsCurrent = ($cachedHash -eq $expectedHash)
    }
    if (-not $archiveIsCurrent) {
        Invoke-WebRequest -Uri $zipAsset.browser_download_url -OutFile $zipPath -UseBasicParsing -Headers @{ 'User-Agent' = 'AntiDefender' } -ErrorAction Stop
    }
    $actualHash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToUpperInvariant()
    if ($actualHash -ne $expectedHash) { throw "PowerShell ZIP SHA-256 校验失败：expected=$expectedHash actual=$actualHash" }

    $pwshPath = Join-Path $destination 'pwsh.exe'
    $installedRuntimeIsCurrent = Test-AntiDefenderPowerShellHost -Path $pwshPath -ExactVersion ([version]$version)
    if ($installedRuntimeIsCurrent) {
        $installedSignature = Get-AuthenticodeSignature -LiteralPath $pwshPath
        $installedRuntimeIsCurrent = $installedSignature.Status -eq 'Valid' -and $installedSignature.SignerCertificate.Subject -match '(?i)Microsoft Corporation'
    }
    if (-not $installedRuntimeIsCurrent) {
        New-Item -ItemType Directory -Path $stageRoot -Force | Out-Null
        Expand-Archive -LiteralPath $zipPath -DestinationPath $stageRoot -Force
        $stagedPwsh = Join-Path $stageRoot 'pwsh.exe'
        if (-not (Test-Path -LiteralPath $stagedPwsh -PathType Leaf)) { throw "PowerShell ZIP 解压后缺少 pwsh.exe：$assetName" }
        $signature = Get-AuthenticodeSignature -LiteralPath $stagedPwsh
        if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(?i)Microsoft Corporation') {
            throw "PowerShell pwsh.exe 的 Microsoft Authenticode 签名验证失败：status=$($signature.Status)"
        }
        if (-not (Test-AntiDefenderPowerShellHost -Path $stagedPwsh -ExactVersion ([version]$version))) {
            throw "下载的 PowerShell 暂存运行时不能以预期版本启动：$version"
        }
        $layoutModule = Join-Path $ToolRoot 'scripts\modules\RuntimeLayout.psm1'
        Import-Module -Name $layoutModule -Force -ErrorAction Stop
        Publish-AntiDefenderVerifiedRuntime -ToolRoot $ToolRoot -Module 'powershell' -StagePath $stageRoot | Out-Null
        if (-not (Test-AntiDefenderPowerShellHost -Path $pwshPath -ExactVersion ([version]$version))) {
            throw "安装后的 PowerShell 运行时启动探测失败：$pwshPath"
        }
    }
    if (-not (Test-AntiDefenderPowerShellHost -Path $pwshPath -ExactVersion ([version]$version))) {
        throw "下载的 PowerShell 运行时验证失败：$pwshPath"
    }

    $integrity = [ordered]@{
        Version = $version
        Architecture = $architecture
        Asset = $assetName
        Sha256 = $expectedHash
        Source = $zipAsset.browser_download_url
        UpdatedUtc = [DateTime]::UtcNow.ToString('o')
    }
    [IO.File]::WriteAllText((Join-Path $destination 'AntiDefenderRuntime.json'), ($integrity | ConvertTo-Json -Depth 4), (New-Object System.Text.UTF8Encoding($false)))
    return [pscustomobject]@{ Version = $version; Path = $pwshPath; ArchivePath = $zipPath; Sha256 = $expectedHash; Architecture = $architecture }
}

function Update-AntiDefenderPowerShellRuntimeManifest {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ToolRoot)

    $manifestPath = Join-Path $ToolRoot 'Sha256Sums.txt'
    $runtimeRoot = Join-Path $ToolRoot 'runtimes\powershell'
    if (-not (Test-Path -LiteralPath $manifestPath -PathType Leaf)) { return }
    $existingLines = @(Get-Content -LiteralPath $manifestPath -ErrorAction Stop | Where-Object { $_ -notmatch '^\s*[0-9A-Fa-f]{64}\s+\*runtimes\\(?:dependencies\\)?powershell\\' })
    $runtimeLines = @()
    foreach ($file in @(Get-ChildItem -LiteralPath $runtimeRoot -File -Recurse | Sort-Object FullName)) {
        $relativePath = $file.FullName.Substring(([IO.Path]::GetFullPath($ToolRoot).TrimEnd('\') + '\').Length).Replace('/', '\')
        $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToUpperInvariant()
        $runtimeLines += ('{0} *{1}' -f $hash, $relativePath)
    }
    $allLines = @($existingLines + $runtimeLines | Sort-Object -Unique)
    $temporaryPath = $manifestPath + '.tmp'
    [IO.File]::WriteAllLines($temporaryPath, [string[]]$allLines, [Text.Encoding]::ASCII)
    Move-Item -LiteralPath $temporaryPath -Destination $manifestPath -Force
}

Export-ModuleMember -Function Get-AntiDefenderPowerShellArchitecture, Test-AntiDefenderPowerShellHost, Get-AntiDefenderPowerShellPath, Get-AntiDefenderPowerShellRuntime, Update-AntiDefenderPowerShellRuntimeManifest
