[CmdletBinding()]
param(
    [ValidateSet('Validate', 'Format', 'Lint', 'Test', 'Build', 'Release', 'ReleaseTool', 'BuildMain', 'FinalizeRelease')]
    [string]$Action = 'Validate',
    [switch]$MainOnly,
    [string]$LauncherOutputPath,
    [switch]$SkipAssetPreparation,
    [switch]$ValidateOnly
)

$ErrorActionPreference = 'Stop'
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$toolchainRoot = Join-Path $repoRoot 'runtimes\toolchains'
$env:CARGO_HOME = Join-Path $toolchainRoot 'cargo-home'
$env:RUSTUP_HOME = Join-Path $toolchainRoot 'rustup-home'
$cargoConfig = Join-Path $repoRoot 'configs\.cargo\config.toml'
$mingwBin = Join-Path $toolchainRoot 'mingw\mingw64\bin'
$env:PATH = "$mingwBin;$env:CARGO_HOME\bin;$env:PATH"
$rustup = Join-Path $env:CARGO_HOME 'bin\rustup.exe'

if (-not (Test-Path -LiteralPath $rustup -PathType Leaf)) {
    throw "项目本地 rustup 不存在：$rustup"
}
if (-not (Test-Path -LiteralPath $cargoConfig -PathType Leaf)) {
    throw "项目 Cargo 配置不存在：$cargoConfig"
}
if (-not (Test-Path -LiteralPath (Join-Path $mingwBin 'gcc.exe') -PathType Leaf)) {
    throw "项目本地 MinGW-w64 gcc 不存在：$mingwBin"
}

$orchestrator = Join-Path $repoRoot 'outputs\cargo-target\x86_64-pc-windows-gnu\debug\build-orchestrator.exe'
Push-Location $repoRoot
try {
    & $rustup run stable-x86_64-pc-windows-gnu cargo --config $cargoConfig build -p build-orchestrator --bin build-orchestrator --locked --jobs 4
    if ($LASTEXITCODE -ne 0) {
        throw "Rust build orchestrator bootstrap failed with exit code $LASTEXITCODE."
    }
}
finally {
    Pop-Location
}
if (-not (Test-Path -LiteralPath $orchestrator -PathType Leaf)) {
    throw "Rust build orchestrator binary is missing: $orchestrator"
}

$runnerArguments = @()
if ($MainOnly) {
    $runnerArguments += '--main-only'
}
if (-not [string]::IsNullOrWhiteSpace($LauncherOutputPath)) {
    $runnerArguments += @('--launcher-output', $LauncherOutputPath)
}
if ($SkipAssetPreparation) {
    $runnerArguments += '--skip-asset-preparation'
}
if ($ValidateOnly) {
    $runnerArguments += '--validate-only'
}

& $orchestrator $Action @runnerArguments
if ($LASTEXITCODE -ne 0) {
    throw "Rust build action '$Action' failed with exit code $LASTEXITCODE."
}
