Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Get-DefenderReleaseVersion {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$SoftInfoPath)

    $softInfo = Get-Content -LiteralPath $SoftInfoPath -Raw -Encoding UTF8 | ConvertFrom-Json
    $version = [string]$softInfo.softVersion
    if ($version -notmatch '^\d+(?:\.\d+){1,3}(?:[-+][A-Za-z0-9.-]+|[A-Za-z][A-Za-z0-9.-]*)?$') {
        throw "Invalid release version in SoftInfo.json: '$version'"
    }
    return $version
}

function Get-DefenderReleaseFileMap {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$StagePath)

    $stageRoot = [IO.Path]::GetFullPath($StagePath).TrimEnd([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar)
    if (-not (Test-Path -LiteralPath $stageRoot -PathType Container)) { throw "Release staging directory is missing: $stageRoot" }
    $prefix = $stageRoot + [IO.Path]::DirectorySeparatorChar
    $files = Get-ChildItem -LiteralPath $stageRoot -File -Recurse | Where-Object { $_.Name -ne 'Sha256Sums.txt' }
    $map = @{}
    foreach ($file in $files) {
        $relative = $file.FullName.Substring($prefix.Length).Replace('\', '/')
        if ($relative -match '(^|/)\.\.?(/|$)' -or $relative.StartsWith('/')) { throw "Unsafe release path: $relative" }
        $map[$relative] = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToUpperInvariant()
    }
    return $map
}

function New-DefenderReleaseHashManifest {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$StagePath)

    $map = Get-DefenderReleaseFileMap -StagePath $StagePath
    $lines = foreach ($path in ($map.Keys | Sort-Object)) { '{0} *{1}' -f $map[$path], $path.Replace('/', '\') }
    [IO.File]::WriteAllLines((Join-Path $StagePath 'Sha256Sums.txt'), [string[]]$lines, (New-Object Text.UTF8Encoding($false)))
    return $map
}

function Get-DefenderReleaseManifestMap {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ManifestPath)

    if (-not (Test-Path -LiteralPath $ManifestPath -PathType Leaf)) { throw "SHA-256 manifest is missing: $ManifestPath" }
    $map = @{}
    foreach ($line in (Get-Content -LiteralPath $ManifestPath -Encoding UTF8)) {
        if ([string]::IsNullOrWhiteSpace($line)) { continue }
        if ($line -notmatch '^([0-9A-Fa-f]{64}) \*(.+)$') { throw "Invalid SHA-256 manifest row: $line" }
        $relative = $Matches[2].Replace('\', '/')
        if ($relative -match '(^|/)\.\.?(/|$)' -or $relative.StartsWith('/') -or $relative -match '^[A-Za-z]:') { throw "Unsafe path in SHA-256 manifest: $relative" }
        if ($map.ContainsKey($relative)) { throw "Duplicate path in SHA-256 manifest: $relative" }
        $map[$relative] = $Matches[1].ToUpperInvariant()
    }
    return $map
}

function Test-DefenderReleaseStageIntegrity {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$StagePath)

    $actual = Get-DefenderReleaseFileMap -StagePath $StagePath
    $manifest = Get-DefenderReleaseManifestMap -ManifestPath (Join-Path $StagePath 'Sha256Sums.txt')
    $missing = @($actual.Keys | Where-Object { -not $manifest.ContainsKey($_) })
    $extra = @($manifest.Keys | Where-Object { -not $actual.Contains($_) })
    $mismatch = @($actual.Keys | Where-Object { $manifest.ContainsKey($_) -and $manifest[$_] -ne $actual[$_] })
    if ($missing.Count -or $extra.Count -or $mismatch.Count) {
        throw "Release SHA-256 manifest validation failed. Missing=$($missing -join ','); Extra=$($extra -join ','); Mismatch=$($mismatch -join ',')"
    }
    return $actual
}

function Test-DefenderReleaseArchiveIntegrity {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ArchivePath,
        [Parameter(Mandatory = $true)][string]$StagePath
    )

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $expected = Test-DefenderReleaseStageIntegrity -StagePath $StagePath
    $manifestHash = (Get-FileHash -LiteralPath (Join-Path $StagePath 'Sha256Sums.txt') -Algorithm SHA256).Hash.ToUpperInvariant()
    $expected['Sha256Sums.txt'] = $manifestHash
    $zip = [IO.Compression.ZipFile]::OpenRead($ArchivePath)
    try {
        $entries = @{}
        foreach ($entry in $zip.Entries) {
            if ($entry.FullName.EndsWith('/')) { continue }
            $name = $entry.FullName.Replace('\', '/')
            if ($name -match '(^|/)\.\.?(/|$)' -or $name.StartsWith('/') -or $name -match '^[A-Za-z]:') { throw "Unsafe path in release ZIP: $name" }
            if ($entries.ContainsKey($name)) { throw "Duplicate ZIP entry: $name" }
            $entries[$name] = $entry
        }
        $missing = @($expected.Keys | Where-Object { -not $entries.ContainsKey($_) })
        $extra = @($entries.Keys | Where-Object { -not $expected.ContainsKey($_) })
        if ($missing.Count -or $extra.Count) { throw "ZIP entry set differs from staging. Missing=$($missing -join ','); Unexpected=$($extra -join ',')" }
        foreach ($name in $expected.Keys) {
            $stream = $entries[$name].Open()
            $sha = [Security.Cryptography.SHA256]::Create()
            try { $hash = [Convert]::ToHexString($sha.ComputeHash($stream)) } finally { $stream.Dispose(); $sha.Dispose() }
            if ($hash -ne $expected[$name]) { throw "ZIP content SHA-256 mismatch: $name" }
        }
        return [pscustomobject]@{ Entries = $entries.Count; Sha256Covered = $expected.Count - 1 }
    }
    finally { $zip.Dispose() }
}

Export-ModuleMember -Function Get-DefenderReleaseVersion, Get-DefenderReleaseFileMap, New-DefenderReleaseHashManifest, Get-DefenderReleaseManifestMap, Test-DefenderReleaseStageIntegrity, Test-DefenderReleaseArchiveIntegrity
