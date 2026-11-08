[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$LogPath,
    [switch]$RuntimePrepared,
    [switch]$StoreOnly,
    [switch]$StorePrepared
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSEdition -ne 'Core' -or $PSVersionTable.PSVersion.Major -lt 7) {
    throw 'Software updates must run in PowerShell 7.'
}
$script:Utf8Encoding = New-Object System.Text.UTF8Encoding($false)
try { [Console]::OutputEncoding = $script:Utf8Encoding } catch { }
try { $OutputEncoding = $script:Utf8Encoding } catch { }
function Write-SoftwareUpdateLog {
    param(
        [Parameter(Mandatory = $true)][string]$Message,
        [ValidateSet('INFO', 'WARN', 'ERROR')][string]$Level = 'INFO'
    )

    $line = '{0} [{1}] {2}' -f (Get-Date -Format 'yyyy年MM月dd日 HH:mm:ss.fff'), $Level, $Message
    Write-Host $line
    [IO.File]::AppendAllText($script:LogPath, $line + [Environment]::NewLine, (New-Object System.Text.UTF8Encoding($false)))
}

function Get-SoftwareUpdateRuntimeArchitecture {
    $architecture = [string]$env:PROCESSOR_ARCHITECTURE
    if (-not [string]::IsNullOrWhiteSpace($env:PROCESSOR_ARCHITEW6432)) {
        $architecture = [string]$env:PROCESSOR_ARCHITEW6432
    }

    switch -Regex ($architecture) {
        '(?i)^AMD64$' { return 'x64' }
        '(?i)^ARM64$' { return 'arm64' }
        default { throw "随包 WinGet 当前仅包含 x64/ARM64 依赖，无法为设备架构 '$architecture' 部署。" }
    }
}

function Get-SoftwareUpdateRuntimeAssets {
    param([Parameter(Mandatory = $true)][ValidateSet('x64', 'arm64')][string]$Architecture)

    $runtimeRoot = Join-Path (Split-Path -Parent $PSScriptRoot) 'runtimes\winget'
    $hashes = @{
        'Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.msixbundle' = '65DEA9C01CE08EE7B763366B27C0E651F97DB857C11CA9B9C301826C10092F2E'
        'e53e159d00e04f729cc2180cffd1c02e_License1.xml' = 'BCB15118EC47DF24E3E6013A7006147C3A15B3A8104ED660FE87C8B4ED01F485'
    }
    if ($Architecture -eq 'x64') {
        $hashes['dependencies\x64\Microsoft.VCLibs.140.00_14.0.33519.0_x64.appx'] = '9C17B521F9D690A1F504DA5108ED6EEC5669EB3A8FD1331EEF43E40D84E74283'
        $hashes['dependencies\x64\Microsoft.VCLibs.140.00.UWPDesktop_14.0.33728.0_x64.appx'] = '077A3D1A5D0622BD3004DCA85F5E192D6E98EC79B83D4AA06766759EA6C09C3D'
        $hashes['dependencies\x64\Microsoft.WindowsAppRuntime.1.8_8000.616.304.0_x64.appx'] = 'A31595CC4B5AEBC18466EC24E8D4B566FE0FCAFB52D833B6D139B8691D0E5177'
    }
    else {
        $hashes['dependencies\arm64\Microsoft.VCLibs.140.00_14.0.33519.0_arm64.appx'] = 'C73D0F55DDA331F9DCBEFC99FF5A420B62120773D2917387639382AA478533EE'
        $hashes['dependencies\arm64\Microsoft.VCLibs.140.00.UWPDesktop_14.0.33728.0_arm64.appx'] = '831118F2F5CAC8E29284E4ECC23BF4236436CCC2EA4A7C225C4946F8CFD29DD3'
        $hashes['dependencies\arm64\Microsoft.WindowsAppRuntime.1.8_8000.616.304.0_arm64.appx'] = '70A518282C2CE7FF7579870958C059BED48323BEF9B1020632BA10C41BAC27A0'
    }

    $assets = @()
    foreach ($relativePath in $hashes.Keys) {
        $path = Join-Path $runtimeRoot $relativePath
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
            throw "随包 WinGet 文件缺失：$path"
        }
        $actualHash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
        if ($actualHash -ne $hashes[$relativePath]) {
            throw "随包 WinGet 文件 SHA-256 校验失败：$path"
        }
        if ($relativePath -like 'dependencies\*') { $assets += $path }
    }

    return [pscustomobject][ordered]@{
        RuntimeRoot = $runtimeRoot
        BundlePath = Join-Path $runtimeRoot 'Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.msixbundle'
        DependencyPaths = $assets
        Architecture = $Architecture
    }
}

function Get-SoftwareUpdateWinGetPath {
    $packages = @()
    try { $packages = @(Get-AppxPackage -Name 'Microsoft.DesktopAppInstaller' -ErrorAction Stop | Sort-Object Version -Descending) } catch { }
    foreach ($package in $packages) {
        $candidate = Join-Path $package.InstallLocation 'winget.exe'
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { return $candidate }
    }

    $command = Get-Command -Name 'winget.exe' -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($null -ne $command -and -not [string]::IsNullOrWhiteSpace($command.Source)) {
        $windowsAppsAliasRoot = Join-Path $env:LOCALAPPDATA 'Microsoft\WindowsApps'
        if (-not $command.Source.StartsWith($windowsAppsAliasRoot, [System.StringComparison]::OrdinalIgnoreCase) -and
            (Test-Path -LiteralPath $command.Source -PathType Leaf)) { return $command.Source }
    }
    return $null
}

function Get-SoftwareUpdateStoreCliPath {
    $storeCliPath = $null
    if (-not [string]::IsNullOrWhiteSpace($env:LOCALAPPDATA)) {
        $aliasPath = Join-Path $env:LOCALAPPDATA 'Microsoft\WindowsApps\store.exe'
        if (Test-Path -LiteralPath $aliasPath -PathType Leaf) { $storeCliPath = $aliasPath }
    }

    if (-not $storeCliPath) {
        $command = Get-Command -Name 'store.exe' -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($null -ne $command -and -not [string]::IsNullOrWhiteSpace($command.Source)) {
            $storeCliPath = $command.Source
        }
    }

    if (-not $storeCliPath) { return $null }
    try {
        $helpOutput = @(& $storeCliPath 'updates' '--help' 2>&1)
        $helpExitCode = $LASTEXITCODE
        $helpText = ($helpOutput | ForEach-Object { [string]$_ }) -join "`n"
        if ($helpExitCode -eq 0 -and $helpText -match '(?m)--apply') { return $storeCliPath }
        Write-SoftwareUpdateLog ("检测到 store.exe，但不支持 store updates --apply；helpExit={0}。将尝试 WinGet msstore 兼容路径。" -f $helpExitCode) 'WARN'
    }
    catch {
        Write-SoftwareUpdateLog ("Store CLI 能力探测失败：{0}。将尝试 WinGet msstore 兼容路径。" -f $_.Exception.Message) 'WARN'
    }
    return $null
}

function Test-SoftwareUpdateWinGetSupport {
    $currentVersion = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion' -ErrorAction SilentlyContinue
    $productName = if ($null -ne $currentVersion) { [string]$currentVersion.ProductName } else { [string][Environment]::OSVersion.VersionString }
    $buildText = if ($null -ne $currentVersion) { [string]$currentVersion.CurrentBuildNumber } else { '' }
    $build = 0
    if (-not [int]::TryParse($buildText, [ref]$build)) { $build = [Environment]::OSVersion.Version.Build }

    if ($productName -match '(?i)server') {
        return [pscustomobject]@{ Supported = ($build -ge 26100); ProductName = $productName; Build = $build; Minimum = 'Windows Server 2025 (build 26100)' }
    }
    return [pscustomobject]@{ Supported = ($build -ge 17763); ProductName = $productName; Build = $build; Minimum = 'Windows 10 version 1809 (build 17763)' }
}

function Install-SoftwareUpdateWinGet {
    param([Parameter(Mandatory = $true)][object]$RuntimeAssets)

    $addAppxPackage = Get-Command -Name Add-AppxPackage -ErrorAction SilentlyContinue
    $getAppxPackage = Get-Command -Name Get-AppxPackage -ErrorAction SilentlyContinue
    foreach ($appxCommand in (@($addAppxPackage, $getAppxPackage) | Where-Object { $null -ne $_ -and $null -ne $_.Module -and $_.Module.Path })) {
        if ($appxCommand.Module.Path -match '(?i)\\WindowsPowerShell\\v1\.0\\Modules\\') {
            throw "AppX command '$($appxCommand.Name)' resolved to a Windows PowerShell module; compatibility hosts are disabled."
        }
    }
    if ($null -eq $addAppxPackage -or $null -eq $getAppxPackage) {
        throw 'WinGet is missing and the PowerShell 7 session has no native AppX deployment commands; install App Installer, then retry. No Windows PowerShell fallback was attempted.'
    }

    Write-SoftwareUpdateLog ("未找到可用 WinGet，开始从本地运行包部署 App Installer：version=1.29.380 architecture={0}" -f $RuntimeAssets.Architecture) 'WARN'
    Add-AppxPackage -Path $RuntimeAssets.BundlePath -DependencyPath $RuntimeAssets.DependencyPaths -ErrorAction Stop

    $registeredPackage = Get-AppxPackage -Name 'Microsoft.DesktopAppInstaller' -ErrorAction SilentlyContinue |
        Sort-Object Version -Descending |
        Select-Object -First 1
    if ($null -eq $registeredPackage) {
        throw '本地 App Installer 包部署后没有注册到当前登录用户。'
    }
    $candidate = Join-Path $registeredPackage.InstallLocation 'winget.exe'
    if (-not (Test-Path -LiteralPath $candidate -PathType Leaf)) {
        throw "App Installer 已注册，但未找到 WinGet 客户端：$candidate"
    }
    Write-SoftwareUpdateLog ("本地 App Installer 已注册：version={0} location={1}" -f $registeredPackage.Version, $registeredPackage.InstallLocation)
}

function Get-SoftwareUpdateBundledWinGetPath {
    $architecture = Get-SoftwareUpdateRuntimeArchitecture
    $runtimeAssets = Get-SoftwareUpdateRuntimeAssets -Architecture $architecture
    $registeredPackage = $null
    try {
        $registeredPackage = Get-AppxPackage -Name 'Microsoft.DesktopAppInstaller' -ErrorAction Stop |
            Sort-Object Version -Descending |
            Select-Object -First 1
    }
    catch {
        Write-SoftwareUpdateLog ("读取已注册 App Installer 失败，将部署随包组件：{0}" -f $_.Exception.Message) 'WARN'
    }

    if ($null -eq $registeredPackage) {
        Write-SoftwareUpdateLog 'Store CLI 不可用，开始部署并使用工具内置的 App Installer/WinGet 组件。' 'WARN'
        Install-SoftwareUpdateWinGet -RuntimeAssets $runtimeAssets
        $registeredPackage = Get-AppxPackage -Name 'Microsoft.DesktopAppInstaller' -ErrorAction SilentlyContinue |
            Sort-Object Version -Descending |
            Select-Object -First 1
    }

    if ($null -eq $registeredPackage) {
        throw '工具内置 App Installer 部署后没有注册到当前登录用户。'
    }
    $candidate = Join-Path $registeredPackage.InstallLocation 'winget.exe'
    if (-not (Test-Path -LiteralPath $candidate -PathType Leaf)) {
        throw "已注册 App Installer 中未找到 WinGet 客户端：$candidate"
    }
    Write-SoftwareUpdateLog ("Microsoft Store 回退更新将使用已注册的 App Installer/WinGet 组件：version={0} path={1}" -f $registeredPackage.Version, $candidate)
    return $candidate
}

function Write-SoftwareUpdateCommandOutput {
    param([Parameter(Mandatory = $true)][object[]]$Output)

    foreach ($lineObject in $Output) {
        $line = [string]$lineObject
        Write-Host $line
        [IO.File]::AppendAllText($script:LogPath, $line + [Environment]::NewLine, (New-Object System.Text.UTF8Encoding($false)))
    }
}

function Test-SoftwareUpdateSource {
    param(
        [Parameter(Mandatory = $true)][string]$WinGetPath,
        [Parameter(Mandatory = $true)][ValidateSet('winget', 'msstore')][string]$Source
    )

    Write-SoftwareUpdateLog ("检查 WinGet source：{0}" -f $Source)
    $output = @(& $WinGetPath 'source' 'list' '--name' $Source 2>&1)
    $exitCode = $LASTEXITCODE
    Write-SoftwareUpdateCommandOutput -Output $output
    $outputText = ($output | ForEach-Object { [string]$_ }) -join "`n"
    $nameMatch = [regex]::Match($outputText, '(?im)^\s*(?:Name|名称|Source|来源)\s+(\S+)\s*$')
    $sourceFound = $exitCode -eq 0 -and $nameMatch.Success -and $nameMatch.Groups[1].Value -ieq $Source
    return [pscustomobject]@{ Available = [bool]$sourceFound; ExitCode = $exitCode }
}

function Update-SoftwareUpdateSourceCatalog {
    param(
        [Parameter(Mandatory = $true)][string]$WinGetPath,
        [Parameter(Mandatory = $true)][ValidateSet('winget', 'msstore')][string]$Source
    )

    Write-SoftwareUpdateLog ("刷新 WinGet source catalog：{0}" -f $Source)
    $output = @(& $WinGetPath 'source' 'update' '--name' $Source '--disable-interactivity' 2>&1)
    $exitCode = $LASTEXITCODE
    if ($output.Count -gt 0) { Write-SoftwareUpdateCommandOutput -Output $output }
    Write-SoftwareUpdateLog ("source={0} catalog refresh：exit={1}" -f $Source, $exitCode) $(if ($exitCode -eq 0) { 'INFO' } else { 'WARN' })
    return [pscustomobject]@{ Source = $Source; ExitCode = $exitCode; Succeeded = ($exitCode -eq 0) }
}

function Invoke-SoftwareUpdateStoreCli {
    param([Parameter(Mandatory = $true)][string]$StoreCliPath)

    $startedAt = Get-Date
    Write-SoftwareUpdateLog '微软商店 CLI：查询已安装 Store 应用的待更新列表，并立即应用可用更新；command=store updates --apply'
    try {
        & $StoreCliPath 'updates' '--apply' 2>&1 | ForEach-Object {
            Write-SoftwareUpdateCommandOutput -Output @($_)
        }
        $exitCode = $LASTEXITCODE
        if ($null -eq $exitCode) { $exitCode = 1 }
    }
    catch {
        $exitCode = 1
        Write-SoftwareUpdateLog ("微软商店 CLI 执行异常：{0}" -f $_.Exception.Message) 'ERROR'
    }

    $elapsed = [math]::Round(((Get-Date) - $startedAt).TotalSeconds, 2)
    Write-SoftwareUpdateLog ("微软商店 CLI 结束：exit={0} elapsedSeconds={1}" -f $exitCode, $elapsed) $(if ($exitCode -eq 0) { 'INFO' } else { 'WARN' })
    return [pscustomobject]@{ Source = 'store'; ExitCode = [int]$exitCode; ElapsedSeconds = $elapsed; Succeeded = ([int]$exitCode -eq 0) }
}

function Invoke-SoftwareUpdateSourceUpgrade {
    param(
        [Parameter(Mandatory = $true)][string]$WinGetPath,
        [Parameter(Mandatory = $true)][ValidateSet('winget', 'msstore')][string]$Source,
        [Parameter(Mandatory = $true)][string[]]$Arguments
    )

    $startedAt = Get-Date
    Write-SoftwareUpdateLog ("开始升级 source={0} command=winget {1}" -f $Source, ($Arguments -join ' '))
    try {
        & $WinGetPath @Arguments 2>&1 | ForEach-Object {
            Write-SoftwareUpdateCommandOutput -Output @($_)
        }
        $exitCode = $LASTEXITCODE
        if ($null -eq $exitCode) { $exitCode = 1 }
    }
    catch {
        $exitCode = 1
        Write-SoftwareUpdateLog ("source={0} 执行异常：{1}" -f $Source, $_.Exception.Message) 'ERROR'
    }
    $elapsed = [math]::Round(((Get-Date) - $startedAt).TotalSeconds, 2)
    Write-SoftwareUpdateLog ("source={0} 结束：exit={1} elapsedSeconds={2}" -f $Source, $exitCode, $elapsed) $(if ($exitCode -eq 0) { 'INFO' } else { 'WARN' })
    return [pscustomobject]@{ Source = $Source; ExitCode = $exitCode; ElapsedSeconds = $elapsed; Succeeded = ($exitCode -eq 0) }
}

$script:LogPath = [System.IO.Path]::GetFullPath($LogPath)
$logDirectory = Split-Path -Parent $script:LogPath
New-Item -ItemType Directory -Path $logDirectory -Force | Out-Null
$toolRoot = Split-Path -Parent $PSScriptRoot
$powerShellRuntimeModule = Join-Path $PSScriptRoot 'modules\PowerShellRuntime.psm1'
$exitCode = 1

try {
    if (-not $RuntimePrepared) {
        Write-SoftwareUpdateLog '检查并下载 PowerShell 7 最新正式 ZIP 运行时，随后由该运行时继续更新。'
        if (-not $StoreOnly) {
            $preflightSupport = Test-SoftwareUpdateWinGetSupport
            Write-SoftwareUpdateLog ("WinGet 系统预检：{0} build={1}" -f $preflightSupport.ProductName, $preflightSupport.Build)
        }
        Import-Module -Name $powerShellRuntimeModule -Force -ErrorAction Stop
        Import-Module -Name (Join-Path $PSScriptRoot 'modules\DownloadCache.psm1') -Force -ErrorAction Stop
        $powerShellRuntime = Get-AntiDefenderPowerShellRuntime -ToolRoot $toolRoot
        Update-AntiDefenderPowerShellRuntimeManifest -ToolRoot $toolRoot
        $cacheCleanup = Clear-AntiDefenderOldDownloadCache -ToolRoot $toolRoot -Component 'PowerShell' -FilePatterns @('PowerShell-*-win-*.zip') -KeepPaths @($powerShellRuntime.ArchivePath)
        Write-SoftwareUpdateLog ("已清理旧 PowerShell 下载缓存：removed={0} skipped={1}" -f $cacheCleanup.Removed, $cacheCleanup.Skipped)
        Write-SoftwareUpdateLog ("PowerShell 7 运行时已验证：version={0} architecture={1} path={2} sha256={3}" -f $powerShellRuntime.Version, $powerShellRuntime.Architecture, $powerShellRuntime.Path, $powerShellRuntime.Sha256)
        Write-SoftwareUpdateLog '将使用最新 PowerShell 7 ZIP 运行时重新启动 WinGet 更新流程。'
        $childArguments = @('-NoLogo', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $PSCommandPath, '-LogPath', $script:LogPath, '-RuntimePrepared')
        if ($StoreOnly) { $childArguments += '-StoreOnly' }
        if ($StorePrepared) { $childArguments += '-StorePrepared' }
        & $powerShellRuntime.Path @childArguments
        $childExitCode = $LASTEXITCODE
        if ($childExitCode -ne 0) { Write-SoftwareUpdateLog ("PowerShell 7 更新子进程退出：code={0}" -f $childExitCode) 'ERROR' }
        exit $childExitCode
    }

    if ($PSVersionTable.PSEdition -ne 'Core' -or $PSVersionTable.PSVersion.Major -lt 7) {
        throw '软件更新运行阶段必须由 PowerShell 7 ZIP 运行时执行。'
    }

    $stageResults = @()
    if (-not $StorePrepared) {
        try {
            Import-Module -Name (Join-Path $PSScriptRoot 'modules\SoftwareUpdateStore.psm1') -Force -ErrorAction Stop
            $null = Ensure-SoftwareUpdateStoreRegistration -LogPath $script:LogPath
        }
        catch {
            Write-SoftwareUpdateLog ("Microsoft Store 预检失败；不阻止 WinGet 更新：{0}" -f $_.Exception.Message) 'WARN'
        }
    }

    if (-not $StoreOnly) {
        try {
            Write-SoftwareUpdateLog '开始检查 Windows 与 WinGet 支持状态。'
            $support = Test-SoftwareUpdateWinGetSupport
            Write-SoftwareUpdateLog ("检测到系统：{0}，build={1}" -f $support.ProductName, $support.Build)
            if (-not $support.Supported) {
                throw ("当前设备不支持 WinGet；最低要求为 {0}。" -f $support.Minimum)
            }

            $wingetPath = Get-SoftwareUpdateWinGetPath
            if (-not $wingetPath) {
                $architecture = Get-SoftwareUpdateRuntimeArchitecture
                $runtimeAssets = Get-SoftwareUpdateRuntimeAssets -Architecture $architecture
                Install-SoftwareUpdateWinGet -RuntimeAssets $runtimeAssets
                $wingetPath = Get-SoftwareUpdateWinGetPath
            }
            if (-not $wingetPath) {
                throw 'WinGet 本地部署后仍不可用；请确认 App Installer 已注册到当前用户。'
            }

            Write-SoftwareUpdateLog ("WinGet 已就绪：{0}" -f $wingetPath)
            $versionOutput = @(& $wingetPath '--version' 2>&1)
            $versionExitCode = $LASTEXITCODE
            Write-SoftwareUpdateCommandOutput -Output $versionOutput
            if ($versionExitCode -ne 0) { throw ("WinGet 无法启动：{0}" -f ($versionOutput -join ' ')) }
            Write-SoftwareUpdateLog ("WinGet 版本：{0}" -f ($versionOutput -join ' ').Trim())

            $wingetStage = [pscustomobject]@{
                Source = 'winget'
                Arguments = @('upgrade', '--all', '--source', 'winget', '--force', '--include-unknown')
            }
            try {
                $sourceResult = Test-SoftwareUpdateSource -WinGetPath $wingetPath -Source 'winget'
                if (-not $sourceResult.Available) {
                    Write-SoftwareUpdateLog ("source=winget 不可用，跳过该源；sourceExit={0}" -f $sourceResult.ExitCode) 'ERROR'
                    $stageResults += [pscustomobject]@{ Source = 'winget'; ExitCode = 1; ElapsedSeconds = 0; Succeeded = $false }
                }
                else {
                    $stageResults += Invoke-SoftwareUpdateSourceUpgrade -WinGetPath $wingetPath -Source 'winget' -Arguments $wingetStage.Arguments
                }
            }
            catch {
                Write-SoftwareUpdateLog ("source=winget 阶段失败：{0}" -f $_.Exception.Message) 'ERROR'
                $stageResults += [pscustomobject]@{ Source = 'winget'; ExitCode = 1; ElapsedSeconds = 0; Succeeded = $false }
            }
        }
        catch {
            Write-SoftwareUpdateLog ("WinGet 更新阶段失败：{0}" -f $_.Exception.Message) 'ERROR'
            $stageResults += [pscustomobject]@{ Source = 'winget'; ExitCode = 1; ElapsedSeconds = 0; Succeeded = $false }
        }
    }

    $storeCliPath = Get-SoftwareUpdateStoreCliPath
    if ($storeCliPath) {
        Write-SoftwareUpdateLog ("已检测到 Microsoft Store CLI：{0}" -f $storeCliPath)
        $stageResults += Invoke-SoftwareUpdateStoreCli -StoreCliPath $storeCliPath
    }
    else {
        Write-SoftwareUpdateLog '未找到可用 Microsoft Store CLI（store.exe），改用工具内置 App Installer/WinGet 的 msstore source 更新。' 'WARN'
        try {
            $storeFallbackWinGetPath = Get-SoftwareUpdateBundledWinGetPath
            $storeSourceResult = Test-SoftwareUpdateSource -WinGetPath $storeFallbackWinGetPath -Source 'msstore'
            if (-not $storeSourceResult.Available) {
                Write-SoftwareUpdateLog ("Microsoft Store CLI 与 WinGet msstore source 均不可用；sourceExit={0}" -f $storeSourceResult.ExitCode) 'ERROR'
                $stageResults += [pscustomobject]@{ Source = 'store'; ExitCode = 1; ElapsedSeconds = 0; Succeeded = $false }
            }
            else {
                $null = Update-SoftwareUpdateSourceCatalog -WinGetPath $storeFallbackWinGetPath -Source 'msstore'
                $fallbackResult = Invoke-SoftwareUpdateSourceUpgrade -WinGetPath $storeFallbackWinGetPath -Source 'msstore' -Arguments @('upgrade', '--all', '--source', 'msstore', '--force', '--include-unknown', '--accept-source-agreements', '--accept-package-agreements', '--disable-interactivity')
                $stageResults += [pscustomobject]@{ Source = 'store-fallback'; ExitCode = $fallbackResult.ExitCode; ElapsedSeconds = $fallbackResult.ElapsedSeconds; Succeeded = $fallbackResult.Succeeded }
            }
        }
        catch {
            Write-SoftwareUpdateLog ("Microsoft Store 兼容更新阶段失败：{0}" -f $_.Exception.Message) 'ERROR'
            $stageResults += [pscustomobject]@{ Source = 'store-fallback'; ExitCode = 1; ElapsedSeconds = 0; Succeeded = $false }
        }
    }

    $succeededCount = @($stageResults | Where-Object Succeeded).Count
    if ($succeededCount -eq $stageResults.Count) {
        $exitCode = 0
        $summaryMessage = if ($StoreOnly) { '更新汇总：Microsoft Store 应用更新阶段成功。' } else { '更新汇总：普通 WinGet 源与 Microsoft Store 应用更新阶段均成功。' }
        Write-SoftwareUpdateLog -Message $summaryMessage
    }
    elseif ($succeededCount -gt 0) {
        $exitCode = 2
        $summaryMessage = if ($StoreOnly) { '更新汇总：Microsoft Store 应用更新失败或不可用。' } else { '更新汇总：部分成功；至少一个 source 更新失败或不可用。' }
        Write-SoftwareUpdateLog -Message $summaryMessage -Level 'WARN'
    }
    else {
        $exitCode = 1
        $summaryMessage = if ($StoreOnly) { '更新汇总：Microsoft Store 应用更新失败或不可用。' } else { '更新汇总：所有 source 更新均失败或不可用。' }
        Write-SoftwareUpdateLog -Message $summaryMessage -Level 'ERROR'
    }
}
catch {
    Write-SoftwareUpdateLog $_.Exception.Message 'ERROR'
    $exitCode = 1
}

exit $exitCode
