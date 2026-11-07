Set-StrictMode -Version Latest

$script:OpenFileResourceEnumeratorPath = Join-Path $PSScriptRoot '..\native\AntiDefenderOpenFileResourceEnumerator.cs'

$script:ProtectedProcessNames = @(
    'system', 'registry', 'smss', 'csrss', 'wininit', 'services', 'lsass',
    'winlogon', 'fontdrvhost', 'dwm', 'svchost', 'explorer'
)

function Get-DefenderProcessManagementRawSnapshot {
    [CmdletBinding()]
    param()

    $cimProcesses = @(Get-CimInstance -ClassName Win32_Process -ErrorAction Stop)
    $cimById = @{}
    foreach ($item in $cimProcesses) {
        $cimById[[int]$item.ProcessId] = $item
    }

    $snapshot = @()
    $captureTimestamp = [Diagnostics.Stopwatch]::GetTimestamp()
    foreach ($process in @(Get-Process -ErrorAction SilentlyContinue)) {
        $startTimeTicks = $null
        $imagePath = ''
        $cpuSeconds = $null
        $privateBytes = $null
        try { $startTimeTicks = [int64]$process.StartTime.ToUniversalTime().Ticks } catch { }
        try { $imagePath = [string]$process.Path } catch { }
        try { $cpuSeconds = [double]$process.CPU } catch { }
        try { $privateBytes = [int64]$process.PrivateMemorySize64 } catch { }

        $parentProcessId = $null
        if ($cimById.ContainsKey([int]$process.Id)) {
            $parentProcessId = [int]$cimById[[int]$process.Id].ParentProcessId
        }
        $snapshot += [pscustomobject][ordered]@{
            ProcessId = [int]$process.Id
            Name = [string]$process.ProcessName
            ParentProcessId = $parentProcessId
            StartTimeTicks = $startTimeTicks
            ImagePath = $imagePath
            CpuSeconds = $cpuSeconds
            PrivateBytes = $privateBytes
            CaptureTimestamp = $captureTimestamp
        }
    }
    return $snapshot
}

function Get-DefenderProcessManagementProtectedIds {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][object[]]$Processes)

    $protectedIds = [System.Collections.Generic.HashSet[int]]::new()
    $byId = @{}
    foreach ($process in $Processes) { $byId[[int]$process.ProcessId] = $process }

    $pending = [System.Collections.Generic.Queue[int]]::new()
    $pending.Enqueue([int]$PID)
    while ($pending.Count -gt 0) {
        $currentId = $pending.Dequeue()
        if (-not $protectedIds.Add($currentId)) { continue }
        foreach ($child in $Processes) {
            if ($null -ne $child.ParentProcessId -and [int]$child.ParentProcessId -eq $currentId) {
                $pending.Enqueue([int]$child.ProcessId)
            }
        }
    }

    return ,$protectedIds
}

function Get-DefenderProcessManagementProtectionReason {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][object]$Process,
        [Parameter(Mandatory = $true)][System.Collections.Generic.HashSet[int]]$ProtectedIds,
        [Parameter(Mandatory = $true)][string]$ToolRoot
    )

    if ($ProtectedIds.Contains([int]$Process.ProcessId)) { return 'AntiDefender 当前进程树受保护' }
    if ([string]$Process.Name -in $script:ProtectedProcessNames) { return 'Windows 关键进程受保护' }
    if ($null -eq $Process.StartTimeTicks -or [string]::IsNullOrWhiteSpace([string]$Process.ImagePath)) {
        return '无法验证进程身份，禁止结束'
    }
    try {
        $toolRootPath = [IO.Path]::GetFullPath($ToolRoot).TrimEnd('\') + '\'
        $imagePath = [IO.Path]::GetFullPath([string]$Process.ImagePath)
        $windowsRoot = [IO.Path]::GetFullPath($env:WINDIR).TrimEnd('\') + '\'
        if ($imagePath.StartsWith($windowsRoot, [StringComparison]::OrdinalIgnoreCase)) {
            return 'Windows 系统目录进程受保护'
        }
        if ($imagePath.StartsWith($toolRootPath, [StringComparison]::OrdinalIgnoreCase) -or
            [string]::Equals($imagePath, [IO.Path]::GetFullPath((Join-Path $ToolRoot 'AntiDefender.exe')), [StringComparison]::OrdinalIgnoreCase)) {
            return 'AntiDefender 文件受保护'
        }
    }
    catch { return '无法验证进程路径，禁止结束' }
    return ''
}

function Get-DefenderProcessManagementDescendantIds {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][int[]]$RootProcessIds,
        [Parameter(Mandatory = $true)][object[]]$Processes
    )

    $depthById = @{}
    $childrenByParent = @{}
    foreach ($process in $Processes) {
        if ($null -eq $process.ParentProcessId) { continue }
        $parentId = [int]$process.ParentProcessId
        if (-not $childrenByParent.ContainsKey($parentId)) {
            $childrenByParent[$parentId] = [System.Collections.Generic.List[int]]::new()
        }
        $childrenByParent[$parentId].Add([int]$process.ProcessId)
    }
    $queue = [System.Collections.Generic.Queue[object]]::new()
    foreach ($rootId in $RootProcessIds) {
        if (-not $depthById.ContainsKey($rootId)) {
            $depthById[$rootId] = 0
            $queue.Enqueue([pscustomobject]@{ ProcessId = $rootId; Depth = 0 })
        }
    }
    while ($queue.Count -gt 0) {
        $current = $queue.Dequeue()
        if (-not $childrenByParent.ContainsKey([int]$current.ProcessId)) { continue }
        foreach ($childId in $childrenByParent[[int]$current.ProcessId]) {
            if ($depthById.ContainsKey($childId)) { continue }
            $depthById[$childId] = [int]$current.Depth + 1
            $queue.Enqueue([pscustomobject]@{ ProcessId = $childId; Depth = [int]$current.Depth + 1 })
        }
    }

    return $depthById
}

function Get-DefenderProcessManagementSnapshot {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [ValidateRange(250, 5000)][int]$SampleMilliseconds = 750
    )

    $before = @(Get-DefenderProcessManagementRawSnapshot)
    Start-Sleep -Milliseconds $SampleMilliseconds
    $after = @(Get-DefenderProcessManagementRawSnapshot)
    $beforeById = @{}
    foreach ($process in $before) { $beforeById[[int]$process.ProcessId] = $process }

    $totalPhysicalMemory = [int64]0
    try { $totalPhysicalMemory = [int64](Get-CimInstance -ClassName Win32_ComputerSystem -ErrorAction Stop).TotalPhysicalMemory } catch { }
    $logicalCpuCount = [math]::Max(1, [Environment]::ProcessorCount)
    $protectedIds = Get-DefenderProcessManagementProtectedIds -Processes $after
    $rows = @()
    foreach ($process in $after) {
        $cpuPercent = 0.0
        if ($beforeById.ContainsKey([int]$process.ProcessId)) {
            $initial = $beforeById[[int]$process.ProcessId]
            $sameIdentity = ($null -ne $process.StartTimeTicks -and
                $initial.StartTimeTicks -eq $process.StartTimeTicks -and
                [string]::Equals([string]$initial.ImagePath, [string]$process.ImagePath, [StringComparison]::OrdinalIgnoreCase))
            $elapsedSeconds = ($process.CaptureTimestamp - $initial.CaptureTimestamp) / [Diagnostics.Stopwatch]::Frequency
            if ($sameIdentity -and $null -ne $initial.CpuSeconds -and $null -ne $process.CpuSeconds -and $elapsedSeconds -gt 0) {
                $cpuPercent = [math]::Max(0, (($process.CpuSeconds - $initial.CpuSeconds) / $elapsedSeconds / $logicalCpuCount) * 100.0)
            }
        }
        $memoryPercent = if ($totalPhysicalMemory -gt 0 -and $null -ne $process.PrivateBytes) {
            ($process.PrivateBytes / [double]$totalPhysicalMemory) * 100.0
        }
        else { 0.0 }
        $rows += [pscustomobject][ordered]@{
            ProcessId = [int]$process.ProcessId
            Name = [string]$process.Name
            ParentProcessId = $process.ParentProcessId
            StartTimeTicks = $process.StartTimeTicks
            ImagePath = [string]$process.ImagePath
            CpuPercent = [math]::Round($cpuPercent, 1)
            MemoryPercent = [math]::Round($memoryPercent, 2)
            PrivateBytes = $process.PrivateBytes
            ProtectionReason = Get-DefenderProcessManagementProtectionReason -Process $process -ProtectedIds $protectedIds -ToolRoot $ToolRoot
        }
    }

    $childMap = @{}
    foreach ($row in $rows) {
        if ($null -eq $row.ParentProcessId) { continue }
        $parentId = [int]$row.ParentProcessId
        if (-not $childMap.ContainsKey($parentId)) { $childMap[$parentId] = [System.Collections.Generic.List[int]]::new() }
        $childMap[$parentId].Add([int]$row.ProcessId)
    }
    foreach ($row in $rows) {
        $childIds = [System.Collections.Generic.List[int]]::new()
        $visited = [System.Collections.Generic.HashSet[int]]::new()
        $queue = [System.Collections.Generic.Queue[int]]::new()
        if ($childMap.ContainsKey([int]$row.ProcessId)) {
            foreach ($childId in $childMap[[int]$row.ProcessId]) { $queue.Enqueue([int]$childId) }
        }
        while ($queue.Count -gt 0) {
            $childId = $queue.Dequeue()
            if (-not $visited.Add($childId)) { continue }
            $childIds.Add($childId)
            if ($childMap.ContainsKey($childId)) {
                foreach ($grandchildId in $childMap[$childId]) { $queue.Enqueue([int]$grandchildId) }
            }
        }
        $row | Add-Member -NotePropertyName ChildProcessIds -NotePropertyValue $childIds -Force
    }
    return @($rows | Sort-Object Name, ProcessId)
}

function Start-DefenderOpenFileResourceSearch {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][ValidateNotNullOrEmpty()][string]$Keyword,
        [Parameter(Mandatory = $true)][System.Threading.CancellationToken]$CancellationToken
    )

    if ($null -eq ('AntiDefender.Native.OpenFileResourceEnumerator' -as [type])) {
        if (-not (Test-Path -LiteralPath $script:OpenFileResourceEnumeratorPath -PathType Leaf)) {
            throw "原生资源枚举组件缺失：$script:OpenFileResourceEnumeratorPath"
        }
        $null = Add-Type -Path $script:OpenFileResourceEnumeratorPath -ErrorAction Stop
    }
    return [AntiDefender.Native.OpenFileResourceEnumerator]::SearchAsync($Keyword, $CancellationToken)
}

function Stop-DefenderProcessTree {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][object[]]$SelectedProcesses,
        [Parameter(Mandatory = $true)][string]$ToolRoot
    )

    $current = @(Get-DefenderProcessManagementRawSnapshot)
    $currentById = @{}
    foreach ($process in $current) { $currentById[[int]$process.ProcessId] = $process }
    $protectedIds = Get-DefenderProcessManagementProtectedIds -Processes $current
    $selectedById = @{}
    foreach ($selected in $SelectedProcesses) { $selectedById[[int]$selected.ProcessId] = $selected }

    $validRootIds = @()
    $results = [System.Collections.Generic.List[object]]::new()
    foreach ($selected in $selectedById.Values) {
        $id = [int]$selected.ProcessId
        if (-not $currentById.ContainsKey($id)) {
            $results.Add([pscustomobject]@{ ProcessId = $id; Name = [string]$selected.Name; Status = 'AlreadyExited'; Message = '进程已退出。' })
            continue
        }
        $live = $currentById[$id]
        if ($null -eq $selected.StartTimeTicks -or $live.StartTimeTicks -ne $selected.StartTimeTicks -or
            -not [string]::Equals([string]$live.ImagePath, [string]$selected.ImagePath, [StringComparison]::OrdinalIgnoreCase)) {
            $results.Add([pscustomobject]@{ ProcessId = $id; Name = [string]$selected.Name; Status = 'IdentityChanged'; Message = '进程身份已变化，未结束。' })
            continue
        }
        $protection = Get-DefenderProcessManagementProtectionReason -Process $live -ProtectedIds $protectedIds -ToolRoot $ToolRoot
        if (-not [string]::IsNullOrWhiteSpace($protection)) {
            $results.Add([pscustomobject]@{ ProcessId = $id; Name = [string]$selected.Name; Status = 'Protected'; Message = $protection })
            continue
        }
        $validRootIds += $id
    }

    if ($validRootIds.Count -eq 0) { return [pscustomobject]@{ Results = @($results); StoppedCount = 0; FailedCount = $results.Count } }

    $selectedRootSet = [System.Collections.Generic.HashSet[int]]::new()
    foreach ($id in $validRootIds) { [void]$selectedRootSet.Add([int]$id) }
    $treeRootIds = @()
    foreach ($id in $validRootIds) {
        $parentId = $currentById[[int]$id].ParentProcessId
        $hasSelectedAncestor = $false
        $visitedParents = [System.Collections.Generic.HashSet[int]]::new()
        while ($null -ne $parentId -and $visitedParents.Add([int]$parentId)) {
            if ($selectedRootSet.Contains([int]$parentId)) { $hasSelectedAncestor = $true; break }
            if (-not $currentById.ContainsKey([int]$parentId)) { break }
            $parentId = $currentById[[int]$parentId].ParentProcessId
        }
        if (-not $hasSelectedAncestor) { $treeRootIds += [int]$id }
    }

    $depthById = Get-DefenderProcessManagementDescendantIds -RootProcessIds $treeRootIds -Processes $current
    $orderedIds = @($depthById.Keys | Sort-Object { -[int]$depthById[$_] })
    $stoppedCount = 0
    foreach ($idValue in $orderedIds) {
        $id = [int]$idValue
        if (-not $currentById.ContainsKey($id)) { continue }
        $candidate = $currentById[$id]
        $protection = Get-DefenderProcessManagementProtectionReason -Process $candidate -ProtectedIds $protectedIds -ToolRoot $ToolRoot
        if (-not [string]::IsNullOrWhiteSpace($protection)) {
            $results.Add([pscustomobject]@{ ProcessId = $id; Name = [string]$candidate.Name; Status = 'Protected'; Message = $protection })
            continue
        }
        try {
            $liveProcess = Get-Process -Id $id -ErrorAction Stop
            if ($liveProcess.StartTime.ToUniversalTime().Ticks -ne $candidate.StartTimeTicks -or
                -not [string]::Equals([string]$liveProcess.Path, [string]$candidate.ImagePath, [StringComparison]::OrdinalIgnoreCase)) {
                throw '进程身份已变化，未结束。'
            }
            $liveProcess.Kill()
            if (-not $liveProcess.WaitForExit(10000)) { throw '等待进程退出超时。' }
            $results.Add([pscustomobject]@{ ProcessId = $id; Name = [string]$candidate.Name; Status = 'Stopped'; Message = '进程已结束。' })
            $stoppedCount++
        }
        catch {
            $results.Add([pscustomobject]@{ ProcessId = $id; Name = [string]$candidate.Name; Status = 'Failed'; Message = $_.Exception.Message })
        }
    }
    return [pscustomobject]@{ Results = @($results); StoppedCount = $stoppedCount; FailedCount = @($results | Where-Object Status -ne 'Stopped').Count }
}

Export-ModuleMember -Function Get-DefenderProcessManagementSnapshot, Start-DefenderOpenFileResourceSearch, Stop-DefenderProcessTree
