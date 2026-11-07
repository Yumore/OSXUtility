Set-StrictMode -Version Latest

function Publish-AntiDefenderVerifiedRuntime {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][ValidatePattern('^[A-Za-z][A-Za-z0-9]*$')][string]$Module,
        [Parameter(Mandatory = $true)][string]$StagePath
    )

    $root = [IO.Path]::GetFullPath($ToolRoot).TrimEnd('\')
    $downloadsRoot = [IO.Path]::GetFullPath((Join-Path $root 'downloads')).TrimEnd('\')
    $runtimePath = [IO.Path]::GetFullPath((Join-Path $root ('runtimes\' + $Module))).TrimEnd('\')
    $stage = [IO.Path]::GetFullPath($StagePath).TrimEnd('\')
    if (-not $downloadsRoot.StartsWith($root + '\', [StringComparison]::OrdinalIgnoreCase) -or
        -not $runtimePath.StartsWith($root + '\', [StringComparison]::OrdinalIgnoreCase) -or
        -not $stage.StartsWith($downloadsRoot + '\', [StringComparison]::OrdinalIgnoreCase)) {
        throw 'Runtime publication paths must stay under the project runtimes and downloads directories.'
    }
    if (-not (Test-Path -LiteralPath $stage -PathType Container)) { throw "Verified staging directory is missing: $stage" }
    foreach ($path in @($root, $downloadsRoot, $stage, (Split-Path -Parent $runtimePath))) {
        if ((Get-Item -LiteralPath $path -Force -ErrorAction Stop).Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "Runtime publication cannot traverse a reparse point: $path"
        }
    }
    $stagePrefix = $stage + '\'
    $fileHashes = @{}
    foreach ($file in @(Get-ChildItem -LiteralPath $stage -File -Recurse -ErrorAction Stop)) {
        if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Staged runtime contains a reparse point: $($file.FullName)" }
        $fileHashes[$file.FullName.Substring($stagePrefix.Length)] = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash
    }
    if ($fileHashes.Count -eq 0) { throw "Verified staging directory contains no files: $stage" }
    $backup = Join-Path $downloadsRoot ('{0}Previous-{1}' -f $Module, [guid]::NewGuid().ToString('N'))
    $hadRuntime = Test-Path -LiteralPath $runtimePath -PathType Container
    if ($hadRuntime) {
        if ((Get-Item -LiteralPath $runtimePath -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "Runtime directory is a reparse point: $runtimePath"
        }
        [IO.Directory]::Move($runtimePath, $backup)
    }
    try {
        [IO.Directory]::Move($stage, $runtimePath)
        foreach ($relative in $fileHashes.Keys) {
            $published = Join-Path $runtimePath $relative
            if (-not (Test-Path -LiteralPath $published -PathType Leaf) -or
                (Get-FileHash -LiteralPath $published -Algorithm SHA256).Hash -ne $fileHashes[$relative]) {
                throw "Published runtime file differs from verified staging: $relative"
            }
        }
    }
    catch {
        if (Test-Path -LiteralPath $runtimePath -PathType Container) {
            [IO.Directory]::Move($runtimePath, $stage)
        }
        if ($hadRuntime -and (Test-Path -LiteralPath $backup -PathType Container)) {
            [IO.Directory]::Move($backup, $runtimePath)
        }
        throw
    }
    if ($hadRuntime -and (Test-Path -LiteralPath $backup -PathType Container)) {
        Remove-Item -LiteralPath $backup -Recurse -Force -ErrorAction Stop
    }
    return $runtimePath
}

Export-ModuleMember -Function Publish-AntiDefenderVerifiedRuntime
