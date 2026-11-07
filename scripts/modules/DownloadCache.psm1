Set-StrictMode -Version Latest

function Clear-AntiDefenderOldDownloadCache {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][ValidateNotNullOrEmpty()][string]$Component,
        [Parameter(Mandatory = $true)][ValidateNotNullOrEmpty()][string[]]$FilePatterns,
        [string[]]$KeepPaths = @()
    )

    $downloadRoot = [IO.Path]::GetFullPath((Join-Path $ToolRoot 'downloads')).TrimEnd('\')
    $allowedRoot = [IO.Path]::GetFullPath($ToolRoot).TrimEnd('\') + '\'
    if (-not $downloadRoot.StartsWith($allowedRoot, [StringComparison]::OrdinalIgnoreCase)) {
        throw "Refusing to inspect a download cache outside the project directory: $downloadRoot"
    }
    if (-not (Test-Path -LiteralPath $downloadRoot -PathType Container)) {
        return [pscustomobject]@{ Component = $Component; Removed = 0; Skipped = 0 }
    }
    $directoryCursor = $downloadRoot
    while ($directoryCursor) {
        $directoryInfo = Get-Item -LiteralPath $directoryCursor -Force -ErrorAction Stop
        if (($directoryInfo.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw "Refusing to clean a download cache through a symbolic link or junction: $directoryCursor"
        }
        $parentDirectory = [IO.Directory]::GetParent($directoryCursor)
        $directoryCursor = if ($null -eq $parentDirectory) { $null } else { $parentDirectory.FullName }
    }

    $keepSet = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    foreach ($keepPath in $KeepPaths) {
        if ([string]::IsNullOrWhiteSpace($keepPath)) { continue }
        [void]$keepSet.Add([IO.Path]::GetFullPath($keepPath))
    }

    $skipped = 0
    foreach ($pattern in $FilePatterns) {
        if ([string]::IsNullOrWhiteSpace($pattern) -or $pattern.IndexOfAny([char[]]@('\', '/')) -ge 0) {
            throw "Invalid cache file pattern for component '$Component': $pattern"
        }
        foreach ($file in @(Get-ChildItem -LiteralPath $downloadRoot -File -Filter $pattern -ErrorAction Stop)) {
            $fullPath = [IO.Path]::GetFullPath($file.FullName)
            $rootPrefix = $downloadRoot + '\'
            if (($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0 -or
                -not $fullPath.StartsWith($rootPrefix, [StringComparison]::OrdinalIgnoreCase) -or
                $keepSet.Contains($fullPath)) {
                $skipped++
                continue
            }
            # Keep verified download archives across runtime upgrades.
            $skipped++
        }
    }

    return [pscustomobject]@{ Component = $Component; Removed = 0; Skipped = $skipped }
}

Export-ModuleMember -Function Clear-AntiDefenderOldDownloadCache
