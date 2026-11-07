Set-StrictMode -Version Latest

$script:DefenderLogger = [pscustomobject]@{
    ToolRoot              = ''
    LogDirectory          = ''
    RunId                 = ''
    Mode                  = ''
    CurrentLogPath        = ''
    IsInitialized         = $false
    IsIncomplete          = $false
    WriteErrorReported    = $false
    MaxSegmentBytes       = 10MB
    RetentionDays         = 30
    MaxDirectoryBytes     = 1GB
    TargetDirectoryBytes  = 800MB
}

function Get-DefenderLogSegmentPaths {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$BasePath)

    $paths = @($BasePath)
    $directory = Split-Path -Parent $BasePath
    $baseName = [System.IO.Path]::GetFileNameWithoutExtension($BasePath)
    foreach ($file in @(Get-ChildItem -LiteralPath $directory -Filter ($baseName + '.*.log') -File -ErrorAction SilentlyContinue)) {
        if ($file.Name -match ('^' + [regex]::Escape($baseName) + '\.(\d+)\.log$')) {
            $paths += $file.FullName
        }
    }
    return @($paths | Sort-Object { if ($_ -eq $BasePath) { 0 } else { [int]([regex]::Match($_, '\.(\d+)\.log$').Groups[1].Value) } })
}

function Rotate-DefenderLogSegment {
    [CmdletBinding()]
    param()

    $basePath = $script:DefenderLogger.CurrentLogPath
    $paths = @(Get-DefenderLogSegmentPaths -BasePath $basePath)
    for ($index = $paths.Count - 1; $index -ge 0; $index--) {
        $sourcePath = $paths[$index]
        $segmentNumber = if ($sourcePath -eq $basePath) { 1 } else { [int]([regex]::Match($sourcePath, '\.(\d+)\.log$').Groups[1].Value) + 1 }
        $targetPath = '{0}.{1}.log' -f [System.IO.Path]::Combine((Split-Path -Parent $basePath), [System.IO.Path]::GetFileNameWithoutExtension($basePath)), $segmentNumber
        if (Test-Path -LiteralPath $targetPath) { Remove-Item -LiteralPath $targetPath -Force -ErrorAction Stop }
        Move-Item -LiteralPath $sourcePath -Destination $targetPath -ErrorAction Stop
    }
}

function Test-DefenderLogFileActive {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][System.IO.FileInfo]$File)

    if ($File.Name -match '^Run\d{17}P(\d+)[0-9A-F]{6}Log(?:\.\d+)?\.log$') {
        try {
            Get-Process -Id ([int]$Matches[1]) -ErrorAction Stop | Out-Null
            return $true
        }
        catch { return $false }
    }
    if ($File.Name -match '^Launcher(\d{8})Log\.log$' -and $Matches[1] -eq (Get-Date -Format 'yyyyMMdd')) {
        return $true
    }
    return $false
}

function Invoke-DefenderLogRetention {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$LogDirectory)

    $cutoff = (Get-Date).AddDays(-$script:DefenderLogger.RetentionDays)
    $files = @(Get-ChildItem -LiteralPath $LogDirectory -File -Filter '*.log' -Recurse -ErrorAction SilentlyContinue)
    $removedFiles = @()
    foreach ($file in $files) {
        if ($file.LastWriteTime -lt $cutoff -and $file.FullName -ne $script:DefenderLogger.CurrentLogPath -and -not (Test-DefenderLogFileActive -File $file)) {
            try {
                Remove-Item -LiteralPath $file.FullName -Force -ErrorAction Stop
                $removedFiles += ('超期清理：{0} bytes={1}' -f $file.FullName, $file.Length)
            }
            catch {
                $removedFiles += ('超期清理失败：{0} reason={1}' -f $file.FullName, $_.Exception.Message)
            }
        }
    }

    $files = @(Get-ChildItem -LiteralPath $LogDirectory -File -Filter '*.log' -Recurse -ErrorAction SilentlyContinue | Sort-Object LastWriteTime)
    [Int64]$totalBytes = ($files | Measure-Object -Property Length -Sum).Sum
    if ($totalBytes -le $script:DefenderLogger.MaxDirectoryBytes) { return $removedFiles }

    foreach ($file in $files) {
        if ($totalBytes -le $script:DefenderLogger.TargetDirectoryBytes) { break }
        if ($file.FullName -eq $script:DefenderLogger.CurrentLogPath -or (Test-DefenderLogFileActive -File $file)) { continue }
        try {
            Remove-Item -LiteralPath $file.FullName -Force -ErrorAction Stop
            $totalBytes -= [Int64]$file.Length
            $removedFiles += ('容量清理：{0} bytes={1}' -f $file.FullName, $file.Length)
        }
        catch {
            $removedFiles += ('容量清理失败：{0} reason={1}' -f $file.FullName, $_.Exception.Message)
        }
    }
    return $removedFiles
}

function Move-DefenderLegacyLoggerFiles {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ToolRoot)

    $legacyDirectory = Join-Path $ToolRoot 'loggers'
    if (-not (Test-Path -LiteralPath $legacyDirectory -PathType Container)) { return @() }
    $pendingFiles = @()

    foreach ($file in Get-ChildItem -LiteralPath $legacyDirectory -File -Force -ErrorAction SilentlyContinue) {
        $dateDirectory = Join-Path (Join-Path $ToolRoot 'reports') ($file.LastWriteTime.ToString('yyyyMMdd'))
        [IO.Directory]::CreateDirectory($dateDirectory) | Out-Null
        $legacyStem = [IO.Path]::GetFileNameWithoutExtension($file.Name)
        $legacyStem = [regex]::Replace($legacyStem, '[-_ ]+([A-Za-z0-9])', { param($match) $match.Groups[1].Value.ToUpperInvariant() })
        if ($legacyStem.Length -gt 0) { $legacyStem = $legacyStem.Substring(0, 1).ToUpperInvariant() + $legacyStem.Substring(1) }
        $legacyExtension = [IO.Path]::GetExtension($file.Name)
        $destination = Join-Path $dateDirectory ($legacyStem + $legacyExtension)
        try {
            if (Test-Path -LiteralPath $destination -PathType Leaf) {
                $legacyHash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256 -ErrorAction Stop).Hash
                $destinationHash = (Get-FileHash -LiteralPath $destination -Algorithm SHA256 -ErrorAction Stop).Hash
                if ($legacyHash -eq $destinationHash) {
                    [IO.File]::Delete($file.FullName)
                    continue
                }
                $destination = Join-Path $dateDirectory ('LegacyRoot' + $legacyStem + $legacyExtension)
                if (Test-Path -LiteralPath $destination) {
                    $destination = Join-Path $dateDirectory ('LegacyRoot' + [guid]::NewGuid().ToString('N') + $legacyStem + $legacyExtension)
                }
            }
            Move-Item -LiteralPath $file.FullName -Destination $destination -ErrorAction Stop
        }
        catch {
            $pendingFiles += $file.FullName
        }
    }

    if (@(Get-ChildItem -LiteralPath $legacyDirectory -Force -ErrorAction SilentlyContinue).Count -eq 0) {
        try { [IO.Directory]::Delete($legacyDirectory, $false) } catch { }
    }
    return $pendingFiles
}

function Initialize-DefenderLogger {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][string]$RunId,
        [Parameter(Mandatory = $true)][string]$Mode
    )

    $pendingLegacyFiles = @(Move-DefenderLegacyLoggerFiles -ToolRoot $ToolRoot)
    $reportsRoot = Join-Path $ToolRoot 'reports'
    $logDirectory = Join-Path $reportsRoot (Get-Date -Format 'yyyyMMdd')
    [System.IO.Directory]::CreateDirectory($logDirectory) | Out-Null
    $probePath = Join-Path $logDirectory ('.write-probe-{0}.tmp' -f [guid]::NewGuid().ToString('N'))
    try {
        [System.IO.File]::WriteAllText($probePath, '', (New-Object System.Text.UTF8Encoding($false)))
        [System.IO.File]::Delete($probePath)
    }
    catch {
        throw ('日志目录不可写，主程序未启动：{0}' -f $_.Exception.Message)
    }
    $script:DefenderLogger.ToolRoot = $ToolRoot
    $script:DefenderLogger.LogDirectory = $logDirectory
    $script:DefenderLogger.RunId = $RunId
    $script:DefenderLogger.Mode = $Mode
    $script:DefenderLogger.CurrentLogPath = Join-Path $logDirectory ('Run{0}Log.log' -f $RunId)
    $script:DefenderLogger.IsInitialized = $true

    $retentionMessages = @(Invoke-DefenderLogRetention -LogDirectory $reportsRoot)
    Write-DefenderLog -Level INFO -Component 'Logger' -Message ('运行日志初始化完成：{0}' -f $script:DefenderLogger.CurrentLogPath)
    foreach ($pendingFile in $pendingLegacyFiles) {
        Write-DefenderLog -Level WARN -Component 'Logger' -Message ('旧日志仍被其他进程占用，将在后续启动时重试迁移：{0}' -f $pendingFile)
    }
    foreach ($retentionMessage in $retentionMessages) {
        Write-DefenderLog -Component 'Logger' -Message $retentionMessage
    }
}

function ConvertTo-DefenderDisplayLogLine {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$Line,
        [Parameter(Mandatory = $true)][string]$Component,
        [switch]$ProjectAllPaths
    )

    if (-not $ProjectAllPaths -and $Component -notin @('MigrationAudit', 'SoftwareMoveAudit', 'Migration', 'DataMigration', 'UserDataMigration')) {
        return $Line
    }
    if ($Line.Contains('[完整路径请查看 reports 日志]')) { return $Line }

    $pathMatches = @([regex]::Matches($Line, '(?i)(?<drive>[a-z]):\\'))
    if ($pathMatches.Count -eq 0) { return $Line }

    $displayLine = $Line
    for ($index = $pathMatches.Count - 1; $index -ge 0; $index--) {
        $pathMatch = $pathMatches[$index]
        $pathStart = $pathMatch.Index
        $pathEnd = $displayLine.Length
        $nextPathSearchStart = $pathStart + $pathMatch.Length
        if ($nextPathSearchStart -lt $displayLine.Length) {
            $nextPath = [regex]::Match($displayLine.Substring($nextPathSearchStart), '(?i)[a-z]:\\')
            if ($nextPath.Success) {
                $pathEnd = $nextPathSearchStart + $nextPath.Index
            }
        }
        $pathRegion = $displayLine.Substring($pathStart, $pathEnd - $pathStart)
        $fieldBoundary = [regex]::Match($pathRegion, '\s+(?:source|target|path|location|root|destination|quarantine|backup|reason|status|bytes|files|exit|registryLocations)=', [System.Text.RegularExpressions.RegexOptions]::IgnoreCase)
        if ($fieldBoundary.Success) { $pathEnd = $pathStart + $fieldBoundary.Index }

        $pathText = $displayLine.Substring($pathStart, $pathEnd - $pathStart).TrimEnd()
        $relativePath = $pathText.Substring($pathMatch.Length).TrimEnd([char[]]@(' ', '.', ',', ';', ':', ')', ']', '}', '"', "'"))
        $pathSegments = @($relativePath -split '\\')
        $visiblePath = '{0}:\{1}' -f $pathMatch.Groups['drive'].Value.ToUpperInvariant(), $pathSegments[0]
        if ($pathSegments.Count -gt 1 -and -not [string]::IsNullOrWhiteSpace($pathSegments[1])) {
            $visiblePath += '\' + $pathSegments[1]
        }
        $displayLine = $displayLine.Substring(0, $pathStart) + $visiblePath + $displayLine.Substring($pathEnd)
    }
    return $displayLine + ' [完整路径请查看 reports 日志]'
}

function Write-DefenderLog {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][AllowEmptyString()][string]$Message,
        [ValidateSet('INFO', 'WARN', 'ERROR', 'DEBUG')][string]$Level = 'INFO',
        [string]$Component = 'Main',
        [switch]$ReportOnly
    )

    if (-not $script:DefenderLogger.IsInitialized) { return }
    foreach ($rawLine in ($Message -split "`r?`n")) {
        if ([string]::IsNullOrWhiteSpace($rawLine)) { continue }
        $timestamp = Get-Date -Format 'yyyy年MM月dd日 HH:mm:ss.fff'
        $line = '{0} [{1}] [{2}] {3}' -f $timestamp, $Level, $Component, $rawLine.TrimEnd()

        try {
            $currentSize = if (Test-Path -LiteralPath $script:DefenderLogger.CurrentLogPath -PathType Leaf) {
                (Get-Item -LiteralPath $script:DefenderLogger.CurrentLogPath -ErrorAction Stop).Length
            }
            else { 0 }
            $lineBytes = [Text.Encoding]::UTF8.GetByteCount($line + [Environment]::NewLine)
            if ($currentSize + $lineBytes -gt $script:DefenderLogger.MaxSegmentBytes) {
                Rotate-DefenderLogSegment
                $rotationLine = '{0} [INFO] [Logger] 日志达到 10 MiB，已轮转分段。' -f (Get-Date -Format 'yyyy年MM月dd日 HH:mm:ss.fff')
                [System.IO.File]::AppendAllText($script:DefenderLogger.CurrentLogPath, $rotationLine + [Environment]::NewLine, (New-Object System.Text.UTF8Encoding($false)))
                Write-Host $rotationLine
            }
            [System.IO.File]::AppendAllText($script:DefenderLogger.CurrentLogPath, $line + [Environment]::NewLine, (New-Object System.Text.UTF8Encoding($false)))
        }
        catch {
            $script:DefenderLogger.IsIncomplete = $true
            if (-not $script:DefenderLogger.WriteErrorReported) {
                $script:DefenderLogger.WriteErrorReported = $true
                try {
                    [Console]::Error.WriteLine('ERROR: 日志写入失败；业务会继续，但本次日志不完整。{0}' -f $_.Exception.Message)
                }
                catch { }
            }
        }

        if (-not $ReportOnly) {
            $displayLine = ConvertTo-DefenderDisplayLogLine -Line $line -Component $Component
            Write-Host $displayLine
        }
    }
}

function Get-DefenderLoggerIncomplete {
    [CmdletBinding()]
    param()

    return [bool]$script:DefenderLogger.IsIncomplete
}

Export-ModuleMember -Function Initialize-DefenderLogger, Write-DefenderLog, Get-DefenderLoggerIncomplete, ConvertTo-DefenderDisplayLogLine
