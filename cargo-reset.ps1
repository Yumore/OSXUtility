$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath $PSScriptRoot).Path
$tools = Join-Path $repo 'runtimes\toolchains'
$env:CARGO_HOME = Join-Path $tools 'cargo-home'
$env:RUSTUP_HOME = Join-Path $tools 'rustup-home'
$env:RUSTUP_DIST_SERVER = 'https://mirrors.cernet.edu.cn/rustup'
$env:RUSTUP_UPDATE_ROOT = 'https://mirrors.cernet.edu.cn/rustup/rustup'

$proxy = 'http://127.0.0.1:10100'
$proxyUri = [Uri]$proxy
$proxyConnection = New-Object System.Net.Sockets.TcpClient
$proxyWaitHandle = $null
try {
    $proxyConnect = $proxyConnection.BeginConnect($proxyUri.Host, $proxyUri.Port, $null, $null)
    $proxyWaitHandle = $proxyConnect.AsyncWaitHandle
    if (-not $proxyWaitHandle.WaitOne(3000)) {
        throw 'TCP 连接超时（3 秒）。'
    }
    $proxyConnection.EndConnect($proxyConnect)
}
catch {
    throw "本机 HTTP 代理不可用：$proxy。$($_.Exception.Message)"
}
finally {
    if ($proxyWaitHandle) {
        $proxyWaitHandle.Close()
    }
    $proxyConnection.Dispose()
}

$curl = Get-Command -Name 'curl.exe' -CommandType Application -ErrorAction SilentlyContinue
if (-not $curl) {
    throw '找不到 curl.exe，无法下载 rustup-init。'
}

$installer = Join-Path $env:TEMP 'rustup-init.exe'
$downloadArguments = @(
    '--fail'
    '--location'
    '--silent'
    '--show-error'
    '--connect-timeout'
    '10'
    '--max-time'
    '300'
    '--proxy'
    $proxy
    'https://win.rustup.rs/x86_64'
    '--output'
    $installer
)

$nativeErrorActionPreference = $ErrorActionPreference
try {
    $ErrorActionPreference = 'Continue'
    & $curl.Source @downloadArguments
    $downloadExitCode = $LASTEXITCODE
}
finally {
    $ErrorActionPreference = $nativeErrorActionPreference
}
if ($downloadExitCode -ne 0) {
    throw "下载 rustup-init 失败，curl 退出码：$downloadExitCode。请检查代理和网络后重试。"
}

$installerFile = Get-Item -LiteralPath $installer -ErrorAction SilentlyContinue
if (-not $installerFile -or $installerFile.Length -lt 2) {
    throw "rustup-init 下载文件不存在或为空：$installer"
}

$installerStream = [System.IO.File]::OpenRead($installer)
try {
    $installerHeader = New-Object byte[] 2
    $headerBytesRead = $installerStream.Read($installerHeader, 0, 2)
}
finally {
    $installerStream.Dispose()
}
if ($headerBytesRead -ne 2 -or $installerHeader[0] -ne 0x4D -or $installerHeader[1] -ne 0x5A) {
    throw "下载结果不是有效的 Windows 可执行文件：$installer"
}

$expectedToolchain = 'stable-x86_64-pc-windows-gnu'
$previousHttpProxy = [Environment]::GetEnvironmentVariable('http_proxy', 'Process')
$previousHttpsProxy = [Environment]::GetEnvironmentVariable('https_proxy', 'Process')
try {
    $env:http_proxy = $proxy
    $env:https_proxy = $proxy
    $ErrorActionPreference = 'Continue'
    & $installer -y --no-modify-path --profile minimal --component rustfmt,clippy --default-toolchain $expectedToolchain
    $installExitCode = $LASTEXITCODE
}
finally {
    [Environment]::SetEnvironmentVariable('http_proxy', $previousHttpProxy, 'Process')
    [Environment]::SetEnvironmentVariable('https_proxy', $previousHttpsProxy, 'Process')
    $ErrorActionPreference = $nativeErrorActionPreference
}
if ($installExitCode -ne 0) {
    throw "安装 Rustup 失败，rustup-init 退出码：$installExitCode。"
}

$rustup = Join-Path $env:CARGO_HOME 'bin\rustup.exe'
if (-not (Test-Path -LiteralPath $rustup -PathType Leaf)) {
    throw "rustup-init 已退出，但预期的项目本地 rustup.exe 未生成：$rustup"
}

try {
    $ErrorActionPreference = 'Continue'
    $installedToolchains = @(& $rustup toolchain list 2>&1)
    $toolchainListExitCode = $LASTEXITCODE
}
finally {
    $ErrorActionPreference = $nativeErrorActionPreference
}
if ($toolchainListExitCode -ne 0) {
    throw "rustup.exe 已生成，但读取工具链列表失败，退出码：$toolchainListExitCode。"
}
$expectedToolchainInstalled = @(
    $installedToolchains | Where-Object {
        "$_" -match '^\s*stable-x86_64-pc-windows-gnu(\s|$)'
    }
).Count -gt 0
if (-not $expectedToolchainInstalled) {
    throw "未发现预期工具链 $expectedToolchain。请检查 Rustup 镜像配置后重试。"
}

try {
    $ErrorActionPreference = 'Continue'
    $installedComponents = @(& $rustup component list --installed --toolchain $expectedToolchain 2>&1)
    $componentListExitCode = $LASTEXITCODE
}
finally {
    $ErrorActionPreference = $nativeErrorActionPreference
}
if ($componentListExitCode -ne 0) {
    throw "rustup.exe 已生成，但读取已安装组件列表失败，退出码：$componentListExitCode。"
}
$rustDocsInstalled = @(
    $installedComponents | Where-Object {
        "$_" -match '^\s*rust-docs(?:-\S+)?(?:\s|$)'
    }
).Count -gt 0
if ($rustDocsInstalled) {
    try {
        $ErrorActionPreference = 'Continue'
        & $rustup component remove rust-docs --toolchain $expectedToolchain
        $removeRustDocsExitCode = $LASTEXITCODE
    }
    finally {
        $ErrorActionPreference = $nativeErrorActionPreference
    }
    if ($removeRustDocsExitCode -ne 0) {
        throw "移除工具链 rust-docs 组件失败，退出码：$removeRustDocsExitCode。"
    }
    Write-Host '已移除 rust-docs 组件，避免后续更新重复下载。'
}

Write-Host "Rustup 已安装：$rustup"
Write-Host "工具链已就绪：$expectedToolchain"