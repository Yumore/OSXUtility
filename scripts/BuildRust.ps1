[CmdletBinding()]
param(
    [ValidateSet('Validate', 'Format', 'Lint', 'Test', 'Build', 'Release', 'ReleaseTool', 'BuildMain', 'FinalizeRelease')]
    [string]$Action = 'Validate',
    [switch]$MainOnly,
    [string]$LauncherOutputPath,
    [switch]$SkipAssetPreparation,
    [switch]$ValidateOnly,
    [string]$MinGWBinDirectory = $env:OSXUTILITY_MINGW_BIN
)

$ErrorActionPreference = 'Stop'
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$toolchainRoot = Join-Path $repoRoot 'runtimes\toolchains'
$env:CARGO_HOME = if ([string]::IsNullOrWhiteSpace($env:OSXUTILITY_CARGO_HOME)) {
    Join-Path $toolchainRoot 'cargo-home'
} else {
    [IO.Path]::GetFullPath($env:OSXUTILITY_CARGO_HOME)
}
$env:RUSTUP_HOME = if ([string]::IsNullOrWhiteSpace($env:OSXUTILITY_RUSTUP_HOME)) {
    Join-Path $toolchainRoot 'rustup-home'
} else {
    [IO.Path]::GetFullPath($env:OSXUTILITY_RUSTUP_HOME)
}
$env:OSXUTILITY_CARGO_HOME = $env:CARGO_HOME
$env:OSXUTILITY_RUSTUP_HOME = $env:RUSTUP_HOME
$env:CARGO_TARGET_DIR = Join-Path $repoRoot 'outputs\cargo-target'
$cargoConfig = Join-Path $repoRoot 'configs\.cargo\config.toml'
$mingwBin = Join-Path $toolchainRoot 'mingw\mingw64\bin'
if (-not [string]::IsNullOrWhiteSpace($MinGWBinDirectory)) {
    if ($MinGWBinDirectory -notmatch '^(?:[a-zA-Z]:[\\/]|\\\\)') {
        throw 'MinGW bin 必须为绝对路径。'
    }
    $mingwBin = (Resolve-Path -LiteralPath $MinGWBinDirectory -ErrorAction Stop).ProviderPath
}
$gcc = Join-Path $mingwBin 'gcc.exe'
$windres = Join-Path $mingwBin 'windres.exe'
foreach ($tool in @($gcc, $windres)) {
    if (-not (Test-Path -LiteralPath $tool -PathType Leaf)) {
        throw "缺少 $tool。请通过 -MinGWBinDirectory 或 OSXUTILITY_MINGW_BIN 指定含 gcc.exe 和 windres.exe 的 x64 MinGW-w64 bin 目录。"
    }
}
$machine = & $gcc -dumpmachine
if ($LASTEXITCODE -ne 0 -or $machine -ne 'x86_64-w64-mingw32') {
    throw "需要 x86_64-w64-mingw32 GCC，当前目标为 $machine"
}
& $windres --version | Out-Null
if ($LASTEXITCODE -ne 0) { throw "无法运行 $windres" }
$env:OSXUTILITY_MINGW_BIN = $mingwBin
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = $gcc
$env:WINDRES = $windres
$env:PATH = "$mingwBin;$env:CARGO_HOME\bin;$env:PATH"
$rustup = Join-Path $env:CARGO_HOME 'bin\rustup.exe'

if (-not (Test-Path -LiteralPath $rustup -PathType Leaf)) {
    throw "项目本地 rustup 不存在：$rustup"
}
if (-not (Test-Path -LiteralPath $cargoConfig -PathType Leaf)) {
    throw "项目 Cargo 配置不存在：$cargoConfig"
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

switch ($Action) {
    'Release' { Write-Host 'Release 编译完成。尚未部署到项目根目录或生成发行包。' }
    'BuildMain' { Write-Host 'BuildMain 完成。请以发行工具的部署清单为准。' }
    'FinalizeRelease' { Write-Host 'FinalizeRelease 完成。请核对发行工具的校验结果及输出目录。' }
}
