[CmdletBinding()]
param(
    [ValidateSet('Validate', 'Format', 'Lint', 'Test', 'Build', 'Release', 'ReleaseTool')]
    [string]$Action = 'Validate'
)

$ErrorActionPreference = 'Stop'
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$rustRoot = $repoRoot
$toolchainRoot = Join-Path $repoRoot 'runtimes\toolchains'
$env:CARGO_HOME = Join-Path $toolchainRoot 'cargo-home'
$env:RUSTUP_HOME = Join-Path $toolchainRoot 'rustup-home'
$cargoConfig = Join-Path $repoRoot 'configs\.cargo\config.toml'
$mingwBin = Join-Path $toolchainRoot 'mingw\mingw64\bin'
$env:PATH = "$mingwBin;$env:CARGO_HOME\bin;$env:PATH"
$rustup = Join-Path $env:CARGO_HOME 'bin\rustup.exe'

if (-not (Test-Path -LiteralPath $rustup)) {
    throw "项目本地 rustup 不存在：$rustup"
}
if (-not (Test-Path -LiteralPath $cargoConfig -PathType Leaf)) {
    throw "项目 Cargo 配置不存在：$cargoConfig"
}
if (-not (Test-Path -LiteralPath (Join-Path $mingwBin 'gcc.exe'))) {
    throw "项目本地 MinGW-w64 gcc 不存在：$mingwBin"
}

$cargoProcesses = Get-Process -Name cargo,rustc -ErrorAction SilentlyContinue
if ($cargoProcesses) {
    $ids = ($cargoProcesses | ForEach-Object { $_.Id }) -join ', '
    throw "检测到正在运行的 Cargo/Rust 编译进程（PID: $ids）。请等待其结束后再运行。"
}

Push-Location $rustRoot
try {
    function Invoke-Cargo([string[]]$cargoArgs) {
        & $rustup run stable-x86_64-pc-windows-gnu cargo --config $cargoConfig @cargoArgs
        if ($LASTEXITCODE -ne 0) {
            throw "cargo $($cargoArgs -join ' ') 失败，退出码 $LASTEXITCODE。"
        }
    }

    switch ($Action) {
        'Format' { Invoke-Cargo @('fmt', '--all', '--', '--check') }
        'Lint' { Invoke-Cargo @('clippy', '--workspace', '--all-targets', '--locked', '--', '-D', 'warnings') }
        'Test' { Invoke-Cargo @('test', '--workspace', '--locked', '--', '--test-threads=4') }
        'Build' { Invoke-Cargo @('build', '--workspace', '--locked', '--jobs', '4') }
        'Release' { Invoke-Cargo @('build', '-p', 'app-unified', '-p', 'app-cli', '--bins', '--locked', '--jobs', '4', '--release') }
        'ReleaseTool' { Invoke-Cargo @('build', '-p', 'app-cli', '--bin', 'antidefender-release', '--locked', '--jobs', '4', '--release') }
        default {
            Invoke-Cargo @('fmt', '--all', '--', '--check')
            Invoke-Cargo @('clippy', '--workspace', '--all-targets', '--locked', '--', '-D', 'warnings')
            Invoke-Cargo @('test', '--workspace', '--locked', '--', '--test-threads=4')
            Invoke-Cargo @('build', '--workspace', '--locked', '--jobs', '4')
        }
    }
}
finally {
    Pop-Location
}
