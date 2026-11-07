Set-StrictMode -Version Latest
$script:ExceptionCheckCancelFile = $null
$script:ExceptionCheckCancelled = $false

function Test-DefenderExceptionCheckCancellation {
    [CmdletBinding()]
    param()
    if (-not [string]::IsNullOrWhiteSpace($script:ExceptionCheckCancelFile) -and (Test-Path -LiteralPath $script:ExceptionCheckCancelFile -PathType Leaf)) {
        $script:ExceptionCheckCancelled = $true
    }
    return [bool]$script:ExceptionCheckCancelled
}

function Get-DefenderProcessSnapshot {
    [CmdletBinding()]
    param()

    $cimById = @{}
    try {
        foreach ($item in @(Get-CimInstance -ClassName Win32_Process -ErrorAction Stop)) {
            $cimById[[int]$item.ProcessId] = $item
        }
    }
    catch {
        Write-DefenderLog -Level WARN -Component 'ExceptionCheck' -Message ('无法读取父进程信息：{0}' -f $_.Exception.Message)
    }

    $snapshot = @()
    $captureTimestamp = [Diagnostics.Stopwatch]::GetTimestamp()
    foreach ($process in @(Get-Process -ErrorAction SilentlyContinue)) {
        $startTime = $null
        $imagePath = ''
        $cpuSeconds = $null
        $privateBytes = $null
        try { $startTime = $process.StartTime.ToUniversalTime().Ticks } catch { }
        try { $imagePath = [string]$process.Path } catch { }
        try { $cpuSeconds = [double]$process.CPU } catch { }
        try { $privateBytes = [int64]$process.PrivateMemorySize64 } catch { }
        $parentId = $null
        if ($cimById.ContainsKey([int]$process.Id)) {
            try { $parentId = [int]$cimById[[int]$process.Id].ParentProcessId } catch { }
        }
        $snapshot += [pscustomobject][ordered]@{
            ProcessId = [int]$process.Id
            Name = [string]$process.ProcessName
            StartTimeTicks = $startTime
            ImagePath = $imagePath
            ParentProcessId = $parentId
            CpuSeconds = $cpuSeconds
            PrivateBytes = $privateBytes
            CaptureTimestamp = $captureTimestamp
            IdentityReadable = ($null -ne $startTime -and -not [string]::IsNullOrWhiteSpace($imagePath))
        }
    }
    return $snapshot
}

function Get-DefenderHighResourceCandidates {
    [CmdletBinding()]
    param(
        [int]$CpuSampleSeconds = 15,
        [double]$CpuThresholdPercent = 40,
        [double]$PrivateMemoryThresholdPercent = 20
    )

    $before = @(Get-DefenderProcessSnapshot)
    for ($second = 0; $second -lt $CpuSampleSeconds; $second++) {
        if (Test-DefenderExceptionCheckCancellation) { return @() }
        Start-Sleep -Seconds 1
    }
    if (Test-DefenderExceptionCheckCancellation) { return @() }
    $after = @(Get-DefenderProcessSnapshot)
    $afterById = @{}
    foreach ($process in $after) { $afterById[$process.ProcessId] = $process }
    $logicalCpuCount = [math]::Max(1, [Environment]::ProcessorCount)
    $physicalMemory = [int64](Get-CimInstance -ClassName Win32_ComputerSystem -ErrorAction Stop).TotalPhysicalMemory
    $memoryThreshold = [int64]($physicalMemory * ($PrivateMemoryThresholdPercent / 100.0))
    $candidates = @()

    foreach ($initial in $before) {
        if (-not $initial.IdentityReadable -or -not $afterById.ContainsKey($initial.ProcessId)) { continue }
        $current = $afterById[$initial.ProcessId]
        if (-not $current.IdentityReadable -or $initial.StartTimeTicks -ne $current.StartTimeTicks -or
            -not [string]::Equals($initial.ImagePath, $current.ImagePath, [StringComparison]::OrdinalIgnoreCase) -or
            ($null -eq $current.CpuSeconds -and $null -eq $current.PrivateBytes)) { continue }
        $cpuPercent = 0.0
        $elapsedSeconds = ($current.CaptureTimestamp - $initial.CaptureTimestamp) / [Diagnostics.Stopwatch]::Frequency
        if ($null -ne $initial.CpuSeconds -and $null -ne $current.CpuSeconds -and $elapsedSeconds -gt 0) {
            $cpuPercent = [math]::Max(0, (($current.CpuSeconds - $initial.CpuSeconds) / $elapsedSeconds / $logicalCpuCount) * 100.0)
        }
        $memoryEligible = ($null -ne $current.PrivateBytes -and $current.PrivateBytes -ge $memoryThreshold)
        if ($cpuPercent -lt $CpuThresholdPercent -and -not $memoryEligible) { continue }
        $signature = Get-DefenderProcessAuthenticodeState -ImagePath $current.ImagePath
        $candidates += [pscustomobject][ordered]@{
            ProcessId = $current.ProcessId
            Name = $current.Name
            StartTimeTicks = $current.StartTimeTicks
            ImagePath = $current.ImagePath
            ParentProcessId = $current.ParentProcessId
            CpuPercent = [math]::Round($cpuPercent, 2)
            PrivateBytes = $current.PrivateBytes
            SignatureStatus = $signature.Status
            SignatureMessage = $signature.Message
            FileHash = $signature.FileHash
            CandidateEligible = ($signature.Status -in @('NotSigned', 'HashMismatch', 'NotTrusted'))
            IdentityReadable = $true
        }
    }
    return $candidates
}

function Start-DefenderHighResourceCandidateScan {
    [CmdletBinding()]
    param(
        [string]$CancelFile,
        [ValidateRange(1, 120)][int]$CpuSampleSeconds = 15,
        [ValidateRange(1, 100)][double]$CpuThresholdPercent = 40,
        [ValidateRange(1, 100)][double]$PrivateMemoryThresholdPercent = 20
    )

    $script:ExceptionCheckCancelFile = $CancelFile
    $script:ExceptionCheckCancelled = $false
    Write-DefenderLog -Component 'ExceptionCheck' -Message ('开始采样进程：CPU {0}% / {1} 秒或私有内存 {2}% 触发签名检查。' -f $CpuThresholdPercent, $CpuSampleSeconds, $PrivateMemoryThresholdPercent)
    return @(Get-DefenderHighResourceCandidates -CpuSampleSeconds $CpuSampleSeconds -CpuThresholdPercent $CpuThresholdPercent -PrivateMemoryThresholdPercent $PrivateMemoryThresholdPercent)
}

function Get-DefenderProcessAuthenticodeState {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ImagePath)

    try {
        $resolved = Resolve-DefenderPath -Path $ImagePath -RequireExisting
        $hashBefore = (Get-FileHash -LiteralPath $resolved -Algorithm SHA256 -ErrorAction Stop).Hash
        $signature = Get-AuthenticodeSignature -LiteralPath $resolved -ErrorAction Stop
        $hashAfter = (Get-FileHash -LiteralPath $resolved -Algorithm SHA256 -ErrorAction Stop).Hash
        if ($hashBefore -ne $hashAfter) {
            return [pscustomobject][ordered]@{ Status = 'Unknown'; Message = '签名检查期间文件内容发生变化。'; FileHash = '' }
        }
        return [pscustomobject][ordered]@{ Status = [string]$signature.Status; Message = [string]$signature.StatusMessage; FileHash = $hashAfter }
    }
    catch {
        return [pscustomobject][ordered]@{ Status = 'Unknown'; Message = $_.Exception.Message; FileHash = '' }
    }
}

function ConvertTo-DefenderExecutablePath {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$CommandLine)

    $text = [Environment]::ExpandEnvironmentVariables($CommandLine.Trim())
    if ($text -match '^\s*"(?<path>[^"]+\.exe)"(?:\s|$)') { return $Matches.path }
    if ($text -match '^\s*(?<path>.+?\.exe)(?:\s|$)') { return $Matches.path.Trim('"') }
    return ''
}

function Get-DefenderPersistenceReferences {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ImagePath)

    $target = Get-ComparableDefenderPath -Path $ImagePath
    $references = @()
    $registryRoots = @(
        [pscustomobject]@{ Hive = [Microsoft.Win32.RegistryHive]::CurrentUser; View = [Microsoft.Win32.RegistryView]::Registry64; Prefix = 'HKCU64' },
        [pscustomobject]@{ Hive = [Microsoft.Win32.RegistryHive]::CurrentUser; View = [Microsoft.Win32.RegistryView]::Registry32; Prefix = 'HKCU32' },
        [pscustomobject]@{ Hive = [Microsoft.Win32.RegistryHive]::LocalMachine; View = [Microsoft.Win32.RegistryView]::Registry64; Prefix = 'HKLM64' },
        [pscustomobject]@{ Hive = [Microsoft.Win32.RegistryHive]::LocalMachine; View = [Microsoft.Win32.RegistryView]::Registry32; Prefix = 'HKLM32' }
    )
    foreach ($root in $registryRoots) {
        $baseKey = $null
        try {
            $baseKey = [Microsoft.Win32.RegistryKey]::OpenBaseKey($root.Hive, $root.View)
            foreach ($subPath in @('Software\Microsoft\Windows\CurrentVersion\Run', 'Software\Microsoft\Windows\CurrentVersion\RunOnce')) {
                $key = $baseKey.OpenSubKey($subPath, $false)
                if ($null -eq $key) { continue }
                try {
                    foreach ($name in $key.GetValueNames()) {
                        $raw = [string]$key.GetValue($name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
                        $exe = ConvertTo-DefenderExecutablePath -CommandLine $raw
                        if ([string]::IsNullOrWhiteSpace($exe)) { continue }
                        try { $resolved = Get-ComparableDefenderPath -Path $exe } catch { continue }
                        if (-not $resolved.Equals($target, [StringComparison]::OrdinalIgnoreCase)) { continue }
                        $location = '{0}\{1}\{2}' -f $root.Prefix, $subPath, $name
                        $references += [pscustomobject][ordered]@{ Kind = 'RegistryValue'; Location = $location; Name = [string]$name; ResolvedTarget = $resolved; Fingerprint = [string]$raw; ActionCount = 1; Hive = $root.Hive.ToString(); View = $root.View.ToString(); SubPath = $subPath }
                    }
                }
                finally { $key.Dispose() }
            }
        }
        catch { Write-DefenderLog -Level WARN -Component 'ExceptionCheck' -Message ('读取启动注册表失败：view={0} reason={1}' -f $root.View, $_.Exception.Message) }
        finally { if ($null -ne $baseKey) { $baseKey.Dispose() } }
    }

    foreach ($startup in @((Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Startup'), (Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\Startup'))) {
        if (-not (Test-Path -LiteralPath $startup -PathType Container)) { continue }
        foreach ($shortcut in @(Get-ChildItem -LiteralPath $startup -Filter '*.lnk' -File -Force -ErrorAction SilentlyContinue)) {
            try {
                $shell = New-Object -ComObject WScript.Shell
                $targetPath = [string]$shell.CreateShortcut($shortcut.FullName).TargetPath
                if ([string]::IsNullOrWhiteSpace($targetPath)) { continue }
                $resolved = Get-ComparableDefenderPath -Path $targetPath
                if ($resolved.Equals($target, [StringComparison]::OrdinalIgnoreCase)) {
                    $references += [pscustomobject][ordered]@{ Kind = 'Shortcut'; Location = $shortcut.FullName; Name = $shortcut.Name; ResolvedTarget = $resolved; Fingerprint = [string]$shortcut.LastWriteTimeUtc.Ticks; ActionCount = 1 }
                }
            }
            catch { Write-DefenderLog -Level WARN -Component 'ExceptionCheck' -Message ('无法解析启动快捷方式：{0}' -f $shortcut.FullName) }
        }
    }

    try {
        foreach ($service in @(Get-CimInstance -ClassName Win32_Service -ErrorAction Stop)) {
            $exe = ConvertTo-DefenderExecutablePath -CommandLine ([string]$service.PathName)
            if ([string]::IsNullOrWhiteSpace($exe)) { continue }
            try { $resolved = Get-ComparableDefenderPath -Path $exe } catch { continue }
            if ($resolved.Equals($target, [StringComparison]::OrdinalIgnoreCase)) {
                $references += [pscustomobject][ordered]@{ Kind = 'Service'; Location = [string]$service.Name; Name = [string]$service.DisplayName; ResolvedTarget = $resolved; Fingerprint = [string]$service.PathName; ActionCount = 1 }
            }
        }
    }
    catch { Write-DefenderLog -Level WARN -Component 'ExceptionCheck' -Message ('读取服务失败：{0}' -f $_.Exception.Message) }

    try {
        foreach ($task in @(Get-ScheduledTask -ErrorAction Stop)) {
            $actions = @($task.Actions | Where-Object { $_.CimClass.CimClassName -match 'ExecAction' })
            if ($actions.Count -eq 0) { continue }
            $resolvedTargets = @()
            foreach ($action in $actions) {
                $exe = ConvertTo-DefenderExecutablePath -CommandLine ([string]$action.Execute)
                if ([string]::IsNullOrWhiteSpace($exe)) { $resolvedTargets += ''; continue }
                try { $resolvedTargets += (Get-ComparableDefenderPath -Path $exe) } catch { $resolvedTargets += '' }
            }
            $matches = @($resolvedTargets | Where-Object { $_.Equals($target, [StringComparison]::OrdinalIgnoreCase) }).Count
            if ($matches -eq 0) { continue }
            $taskPath = [string]$task.TaskPath + [string]$task.TaskName
            $allActionsMatch = ($matches -eq $resolvedTargets.Count -and @($task.Actions).Count -eq $actions.Count)
            $references += [pscustomobject][ordered]@{ Kind = 'ScheduledTask'; Location = $taskPath; TaskPath = [string]$task.TaskPath; TaskName = [string]$task.TaskName; Name = [string]$task.TaskName; ResolvedTarget = $target; Fingerprint = (($resolvedTargets -join '|') + '|' + $actions.Count); ActionCount = [int]$task.Actions.Count; AllActionsMatch = $allActionsMatch }
        }
    }
    catch { Write-DefenderLog -Level WARN -Component 'ExceptionCheck' -Message ('读取计划任务失败：{0}' -f $_.Exception.Message) }
    return $references
}

function Test-DefenderExceptionProtectedDirectory {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Path, [Parameter(Mandatory = $true)][string]$ToolRoot)

    $candidate = Get-ComparableDefenderPath -Path $Path
    $toolPath = Get-ComparableDefenderPath -Path $ToolRoot
    $toolAncestors = @($toolPath)
    $ancestor = Split-Path -Parent $toolPath
    while (-not [string]::IsNullOrWhiteSpace($ancestor)) {
        $toolAncestors += $ancestor
        $nextAncestor = Split-Path -Parent $ancestor
        if ($nextAncestor -eq $ancestor) { break }
        $ancestor = $nextAncestor
    }
    $roots = @(
        [System.IO.Path]::GetPathRoot($candidate), $env:windir, (Join-Path $env:SystemDrive 'Windows'),
        $toolAncestors,
        [Environment]::GetFolderPath('UserProfile'), [Environment]::GetFolderPath('Desktop'),
        [Environment]::GetFolderPath('MyDocuments'), (Join-Path $env:USERPROFILE 'Downloads'),
        $env:ProgramFiles, ${env:ProgramFiles(x86)}
    ) | Where-Object { -not [string]::IsNullOrWhiteSpace($_) } | Select-Object -Unique
    foreach ($root in $roots) {
        try {
            $normalized = Get-ComparableDefenderPath -Path $root
            if ($candidate.Equals($normalized, [StringComparison]::OrdinalIgnoreCase)) { return $true }
            if ($normalized.Equals($toolPath, [StringComparison]::OrdinalIgnoreCase) -and
                (Test-DefenderPathWithinRoot -Candidate $candidate -Root $normalized)) { return $true }
            if (($normalized -ieq $env:windir -or $normalized -ieq (Join-Path $env:SystemDrive 'Windows')) -and
                (Test-DefenderPathWithinRoot -Candidate $candidate -Root $normalized)) { return $true }
        }
        catch { }
    }
    return $false
}

function Get-DefenderProcessDirectoryPreview {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ImagePath, [Parameter(Mandatory = $true)][string]$ToolRoot)

    $image = Resolve-DefenderPath -Path $ImagePath -RequireExisting
    $parent = [System.IO.Path]::GetDirectoryName($image)
    $pathCursor = $parent
    while (-not [string]::IsNullOrWhiteSpace($pathCursor)) {
        $pathItem = Get-Item -LiteralPath $pathCursor -Force -ErrorAction Stop
        if ($pathItem.Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw ('父目录路径经过重解析点，无法安全枚举：{0}' -f $pathCursor)
        }
        $nextPath = Split-Path -Parent $pathCursor
        if ([string]::IsNullOrWhiteSpace($nextPath) -or $nextPath -eq $pathCursor) { break }
        $pathCursor = $nextPath
    }
    $items = @()
    $stack = New-Object System.Collections.Stack
    $stack.Push($parent)
    while ($stack.Count -gt 0) {
        if (Test-DefenderExceptionCheckCancellation) { throw '用户取消了目录预览。' }
        $directory = [string]$stack.Pop()
        foreach ($item in @(Get-ChildItem -LiteralPath $directory -Force -ErrorAction Stop)) {
            if (Test-DefenderExceptionCheckCancellation) { throw '用户取消了目录预览。' }
            $relative = $item.FullName.Substring($parent.Length).TrimStart('\', '/')
            $reparse = [bool]($item.Attributes -band [IO.FileAttributes]::ReparsePoint)
            $isDirectory = [bool]$item.PSIsContainer
            $length = if ($isDirectory) { [int64]0 } else { [int64]$item.Length }
            $items += [pscustomobject][ordered]@{ RelativePath = $relative; FullName = $item.FullName; IsDirectory = $isDirectory; IsReparsePoint = $reparse; Length = $length; Attributes = [string]$item.Attributes; LastWriteUtcTicks = [int64]$item.LastWriteTimeUtc.Ticks }
            if ($isDirectory -and -not $reparse) { $stack.Push($item.FullName) }
        }
    }
    $fingerprintText = ($items | Sort-Object RelativePath | ForEach-Object { '{0}|{1}|{2}|{3}|{4}|{5}' -f $_.RelativePath, $_.IsDirectory, $_.IsReparsePoint, $_.Length, $_.Attributes, $_.LastWriteUtcTicks }) -join "`n"
    $sha = [Security.Cryptography.SHA256]::Create()
    try { $fingerprint = [Convert]::ToBase64String($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($fingerprintText))) } finally { $sha.Dispose() }
    [int64]$totalBytes = 0
    foreach ($item in $items) { $totalBytes += $item.Length }
    return [pscustomobject][ordered]@{
        ImagePath = $image; ParentDirectory = $parent; Items = $items
        FileCount = @($items | Where-Object { -not $_.IsDirectory }).Count
        DirectoryCount = @($items | Where-Object { $_.IsDirectory }).Count
        TotalBytes = $totalBytes; Fingerprint = $fingerprint
        IsProtected = (Test-DefenderExceptionProtectedDirectory -Path $parent -ToolRoot $ToolRoot)
    }
}

function Test-DefenderProcessDirectoryUnchanged {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][object]$Preview, [Parameter(Mandatory = $true)][string]$ToolRoot)
    try {
        if (-not (Test-Path -LiteralPath $Preview.ParentDirectory -PathType Container)) { return $false }
        $current = Get-DefenderProcessDirectoryPreview -ImagePath $Preview.ImagePath -ToolRoot $ToolRoot
        return $current.Fingerprint -eq $Preview.Fingerprint
    }
    catch { return $false }
}

function Stop-DefenderHighResourceProcess {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][object]$Candidate, [Parameter(Mandatory = $true)][string]$ToolRoot)

    try {
        $processTreeIds = @([int]$PID)
        $processTreeReadable = $true
        try {
            $allProcesses = @(Get-CimInstance -ClassName Win32_Process -ErrorAction Stop)
            $changed = $true
            while ($changed) {
                $changed = $false
                foreach ($entry in $allProcesses) {
                    if ([int]$entry.ParentProcessId -in $processTreeIds -and [int]$entry.ProcessId -notin $processTreeIds) {
                        $processTreeIds += [int]$entry.ProcessId
                        $changed = $true
                    }
                }
            }
        }
        catch { $processTreeReadable = $false }
        if (-not $processTreeReadable) {
            return [pscustomobject]@{ Status = 'Skipped'; ProcessId = $Candidate.ProcessId; Message = '无法核验维护工具进程树，按保护规则跳过。' }
        }
        if ([int]$Candidate.ProcessId -in $processTreeIds) {
            return [pscustomobject]@{ Status = 'Skipped'; ProcessId = $Candidate.ProcessId; Message = '维护工具进程树受到保护。' }
        }
        $process = Get-Process -Id $Candidate.ProcessId -ErrorAction Stop
        $startTicks = $process.StartTime.ToUniversalTime().Ticks
        $path = [string]$process.Path
        if ($startTicks -ne $Candidate.StartTimeTicks -or -not [string]::Equals($path, $Candidate.ImagePath, [StringComparison]::OrdinalIgnoreCase)) {
            return [pscustomobject]@{ Status = 'IdentityChanged'; ProcessId = $Candidate.ProcessId; Message = 'PID、启动时间或映像路径已变化。' }
        }
        $protectedNames = @('system', 'registry', 'smss', 'csrss', 'wininit', 'services', 'lsass', 'winlogon', 'fontdrvhost', 'dwm')
        if ($Candidate.Name -ieq 'explorer' -or $Candidate.Name -in $protectedNames -or $Candidate.ProcessId -eq $PID -or
            (Test-DefenderPathWithinRoot -Candidate $Candidate.ImagePath -Root $env:windir) -or
            (Test-DefenderPathWithinRoot -Candidate $Candidate.ImagePath -Root $ToolRoot)) {
            return [pscustomobject]@{ Status = 'Skipped'; ProcessId = $Candidate.ProcessId; Message = '受保护进程不能结束。' }
        }
        $signature = Get-DefenderProcessAuthenticodeState -ImagePath $Candidate.ImagePath
        if ($signature.Status -notin @('NotSigned', 'HashMismatch', 'NotTrusted') -or $signature.FileHash -ne $Candidate.FileHash) {
            return [pscustomobject]@{ Status = 'IdentityChanged'; ProcessId = $Candidate.ProcessId; Message = '文件哈希或签名状态已变化。' }
        }
        Stop-Process -InputObject $process -Force -ErrorAction Stop
        $process.WaitForExit(10000) | Out-Null
        if (-not $process.HasExited) { return [pscustomobject]@{ Status = 'Failed'; ProcessId = $Candidate.ProcessId; Message = '等待进程退出超时。' } }
        return [pscustomobject]@{ Status = 'Stopped'; ProcessId = $Candidate.ProcessId; Message = '进程已结束。' }
    }
    catch { return [pscustomobject]@{ Status = 'Failed'; ProcessId = $Candidate.ProcessId; Message = $_.Exception.Message } }
}

function Remove-DefenderPersistenceReferences {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][object]$Candidate, [Parameter(Mandatory = $true)][object[]]$References)

    $results = @()
    foreach ($reference in $References) {
        if (Test-DefenderExceptionCheckCancellation) {
            $results += [pscustomobject]@{ Location = $reference.Location; Status = 'Cancelled'; Message = '用户请求取消，后续引用未处理。' }
            break
        }
        try {
            switch ($reference.Kind) {
                'RegistryValue' {
                    $hive = [Microsoft.Win32.RegistryHive]::$($reference.Hive)
                    $view = [Microsoft.Win32.RegistryView]::$($reference.View)
                    $baseKey = [Microsoft.Win32.RegistryKey]::OpenBaseKey($hive, $view)
                    try {
                        $key = $baseKey.OpenSubKey($reference.SubPath, $true)
                        if ($null -eq $key) { throw '注册表键不存在。' }
                        try {
                            $value = [string]$key.GetValue($reference.Name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
                            if ($value -cne $reference.Fingerprint) { throw '注册表值在预览后发生变化。' }
                            $key.DeleteValue($reference.Name, $false)
                        }
                        finally { $key.Dispose() }
                    }
                    finally { $baseKey.Dispose() }
                }
                'Shortcut' {
                    $file = Get-Item -LiteralPath $reference.Location -ErrorAction Stop
                    if ([string]$file.LastWriteTimeUtc.Ticks -cne $reference.Fingerprint) { throw '快捷方式在预览后发生变化。' }
                    $shell = New-Object -ComObject WScript.Shell
                    $currentTarget = [string]$shell.CreateShortcut($reference.Location).TargetPath
                    if ([string]::IsNullOrWhiteSpace($currentTarget)) { throw '快捷方式目标在预览后发生变化。' }
                    $currentComparableTarget = Get-ComparableDefenderPath -Path $currentTarget
                    if (-not $currentComparableTarget.Equals($reference.ResolvedTarget, [StringComparison]::OrdinalIgnoreCase)) { throw '快捷方式目标在预览后发生变化。' }
                    Remove-Item -LiteralPath $reference.Location -Force -ErrorAction Stop
                }
                'Service' {
                    $service = Get-CimInstance -ClassName Win32_Service -Filter ("Name='{0}'" -f $reference.Location.Replace("'", "''")) -ErrorAction Stop
                    if ($null -eq $service -or [string]$service.PathName -cne $reference.Fingerprint) { throw '服务配置在预览后发生变化。' }
                    & sc.exe delete $reference.Location | Out-Null
                    if ($LASTEXITCODE -ne 0) { throw "sc.exe delete exited with $LASTEXITCODE" }
                }
                'ScheduledTask' {
                    if (-not $reference.AllActionsMatch) { throw '任务包含非目标动作，仅报告不删除。' }
                    $taskPath = $reference.TaskPath
                    $taskName = $reference.TaskName
                    $task = Get-ScheduledTask -TaskPath $taskPath -TaskName $taskName -ErrorAction Stop
                    $currentTargets = @()
                    foreach ($action in $task.Actions) {
                        $executable = ConvertTo-DefenderExecutablePath -CommandLine ([string]$action.Execute)
                        if ([string]::IsNullOrWhiteSpace($executable)) { $currentTargets += ''; continue }
                        try { $currentTargets += (Get-ComparableDefenderPath -Path $executable) } catch { $currentTargets += '' }
                    }
                    $current = ($currentTargets -join '|') + '|' + $currentTargets.Count
                    if ($current -cne $reference.Fingerprint) { throw '计划任务动作在预览后发生变化。' }
                    Unregister-ScheduledTask -TaskPath $taskPath -TaskName $taskName -Confirm:$false -ErrorAction Stop
                }
            }
            $results += [pscustomobject]@{ Location = $reference.Location; Status = 'Deleted'; Message = '精确匹配引用已移除。' }
        }
        catch { $results += [pscustomobject]@{ Location = $reference.Location; Status = 'Skipped'; Message = $_.Exception.Message } }
    }
    return $results
}

function Test-DefenderOtherProcessInDirectory {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Directory, [Parameter(Mandatory = $true)][int[]]$ConfirmedProcessIds)

    $others = @()
    try { $processes = @(Get-CimInstance -ClassName Win32_Process -ErrorAction Stop) }
    catch { throw ('无法核验目录占用进程：{0}' -f $_.Exception.Message) }
    foreach ($process in $processes) {
        $processId = [int]$process.ProcessId
        if ($processId -in $ConfirmedProcessIds) { continue }
        $imagePath = [string]$process.ExecutablePath
        if ([string]::IsNullOrWhiteSpace($imagePath)) {
            if ($processId -notin @(0, 4)) { $others += [pscustomobject]@{ ProcessId = $processId; Name = [string]$process.Name; ImagePath = ''; UnknownPath = $true } }
            continue
        }
        try {
            if (Test-DefenderPathWithinRoot -Candidate $imagePath -Root $Directory) { $others += [pscustomobject]@{ ProcessId = $processId; Name = [string]$process.Name; ImagePath = $imagePath } }
        }
        catch { }
    }
    return $others
}

function Remove-DefenderProcessParentDirectory {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][object]$Preview, [Parameter(Mandatory = $true)][string]$ToolRoot, [Parameter(Mandatory = $true)][int[]]$ConfirmedProcessIds)

    if ($Preview.IsProtected -or (Test-DefenderExceptionProtectedDirectory -Path $Preview.ParentDirectory -ToolRoot $ToolRoot)) {
        return [pscustomobject]@{ Status = 'Skipped'; Message = '目标父目录属于保护路径。'; Items = @() }
    }
    try { $otherProcesses = @(Test-DefenderOtherProcessInDirectory -Directory $Preview.ParentDirectory -ConfirmedProcessIds $ConfirmedProcessIds) }
    catch { return [pscustomobject]@{ Status = 'Skipped'; Message = $_.Exception.Message; Items = @() } }
    if ($otherProcesses.Count -gt 0) {
        $ids = @($otherProcesses | ForEach-Object { if ($_.UnknownPath) { '{0} (映像路径未知)' -f $_.ProcessId } else { $_.ProcessId } }) -join ', '
        return [pscustomobject]@{ Status = 'Skipped'; Message = "目录仍有其他进程运行：$ids"; Items = @() }
    }
    if (-not (Test-DefenderProcessDirectoryUnchanged -Preview $Preview -ToolRoot $ToolRoot)) {
        return [pscustomobject]@{ Status = 'Skipped'; Message = '父目录在确认后发生变化。'; Items = @() }
    }
    $outcomes = @()
    $ordered = @($Preview.Items | Sort-Object { $_.RelativePath.Split('\').Count } -Descending)
    foreach ($item in $ordered) {
        if (Test-DefenderExceptionCheckCancellation) {
            $outcomes += [pscustomobject]@{ Path = $item.FullName; Status = 'Cancelled'; Message = '用户请求取消，剩余目录项目未处理。' }
            break
        }
        try {
            $current = Resolve-DefenderPath -Path $item.FullName
            if (-not (Test-DefenderPathWithinRoot -Candidate $current -Root $Preview.ParentDirectory) -or
                [string]::Equals($current, (Get-ComparableDefenderPath -Path $Preview.ParentDirectory), [StringComparison]::OrdinalIgnoreCase)) { throw '项目路径越出目标目录。' }
            $currentItem = Get-Item -LiteralPath $current -Force -ErrorAction Stop
            $currentReparse = [bool]($currentItem.Attributes -band [IO.FileAttributes]::ReparsePoint)
            if ($currentReparse -ne [bool]$item.IsReparsePoint -or [bool]$currentItem.PSIsContainer -ne [bool]$item.IsDirectory -or
                [string]$currentItem.Attributes -cne [string]$item.Attributes -or [int64]$currentItem.LastWriteTimeUtc.Ticks -ne [int64]$item.LastWriteUtcTicks -or
                (-not $item.IsDirectory -and [int64]$currentItem.Length -ne [int64]$item.Length)) { throw '项目在确认后发生变化。' }
            if ($item.IsReparsePoint) {
                Remove-Item -LiteralPath $current -Force -ErrorAction Stop
            }
            elseif ($item.IsDirectory) {
                [System.IO.Directory]::Delete($current, $false)
            }
            else {
                [System.IO.File]::Delete($current)
            }
            $outcomes += [pscustomobject]@{ Path = $item.FullName; Status = 'Deleted' }
        }
        catch { $outcomes += [pscustomobject]@{ Path = $item.FullName; Status = 'Failed'; Message = $_.Exception.Message } }
    }
    if (Test-DefenderExceptionCheckCancellation) {
        $outcomes += [pscustomobject]@{ Path = $Preview.ParentDirectory; Status = 'Cancelled'; Message = '用户请求取消，未删除父目录。' }
    }
    else {
        try {
            [System.IO.Directory]::Delete($Preview.ParentDirectory, $false)
            $outcomes += [pscustomobject]@{ Path = $Preview.ParentDirectory; Status = 'Deleted' }
        }
        catch { $outcomes += [pscustomobject]@{ Path = $Preview.ParentDirectory; Status = 'Failed'; Message = $_.Exception.Message } }
    }
    $status = if (@($outcomes | Where-Object Status -in @('Failed', 'Cancelled')).Count -gt 0) { 'Partial' } else { 'Deleted' }
    return [pscustomobject]@{ Status = $status; Message = '使用 Windows 普通删除；文件数据可能仍可恢复。'; Items = $outcomes }
}

function Get-DefenderHighResourceCandidateGroupPreviews {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][AllowEmptyCollection()][object[]]$Candidates,
        [Parameter(Mandatory = $true)][string]$ToolRoot
    )

    $reportDirectory = Ensure-DefenderDirectory -Path (Join-Path $ToolRoot ('reports\' + (Get-Date -Format 'yyyyMMdd')))
    $stamp = Get-Date -Format 'yyyyMMddHHmmssfff'
    $manifestPath = Join-Path $reportDirectory ('ExceptionCheckManifest{0}.json' -f $stamp)
    $actionReportPath = Join-Path $reportDirectory ('ExceptionCheckActions{0}.jsonl' -f $stamp)
    $groupsByKey = [System.Collections.Generic.Dictionary[string, object]]::new([StringComparer]::OrdinalIgnoreCase)
    $manifestItems = [System.Collections.Generic.List[object]]::new()
    $eligibleCandidates = @($Candidates | Where-Object { $_.CandidateEligible -and $_.IdentityReadable })

    foreach ($candidate in $eligibleCandidates) {
        if (Test-DefenderExceptionCheckCancellation) { break }
        $directoryPreview = $null
        $references = @()
        $previewStatus = 'Ready'
        $previewMessage = ''
        $parentDirectory = ''
        $directoryKey = 'UNKNOWN:{0}' -f [int]$candidate.ProcessId
        try {
            $directoryPreview = Get-DefenderProcessDirectoryPreview -ImagePath $candidate.ImagePath -ToolRoot $ToolRoot
            $parentDirectory = [string]$directoryPreview.ParentDirectory
            $directoryKey = Get-ComparableDefenderPath -Path $parentDirectory
        }
        catch {
            $previewStatus = 'Failed'
            $previewMessage = '目录预览失败：' + $_.Exception.Message
        }
        try {
            $references = @(Get-DefenderPersistenceReferences -ImagePath $candidate.ImagePath)
        }
        catch {
            $previewStatus = 'Failed'
            if ($previewMessage) { $previewMessage += '；' }
            $previewMessage += '持久化引用读取失败：' + $_.Exception.Message
        }

        if (-not $groupsByKey.ContainsKey($directoryKey)) {
            $groupsByKey[$directoryKey] = [pscustomobject]@{
                DirectoryKey = $directoryKey
                ParentDirectory = $parentDirectory
                CandidateList = [System.Collections.Generic.List[object]]::new()
                ReferenceList = [System.Collections.Generic.List[object]]::new()
                DirectoryPreview = $directoryPreview
                PreviewStatus = $previewStatus
                PreviewMessage = $previewMessage
                ManifestPath = $manifestPath
                ActionReportPath = $actionReportPath
            }
        }
        $group = $groupsByKey[$directoryKey]
        $group.CandidateList.Add($candidate)
        if ($previewStatus -ne 'Ready') {
            $group.PreviewStatus = 'Failed'
            if ($group.PreviewMessage -notmatch [regex]::Escape($previewMessage)) {
                if ($group.PreviewMessage) { $group.PreviewMessage += '；' }
                $group.PreviewMessage += $previewMessage
            }
        }
        elseif ($null -ne $directoryPreview) {
            if ($null -eq $group.DirectoryPreview) { $group.DirectoryPreview = $directoryPreview }
            elseif ($group.DirectoryPreview.Fingerprint -ne $directoryPreview.Fingerprint) {
                $group.PreviewStatus = 'Failed'
                $group.PreviewMessage = '同一父目录的候选预览指纹不一致，禁止处置。'
            }
        }

        foreach ($reference in $references) {
            $group.ReferenceList.Add([pscustomobject]@{
                CandidateProcessId = [int]$candidate.ProcessId
                CandidateStartTimeTicks = [int64]$candidate.StartTimeTicks
                CandidateImagePath = [string]$candidate.ImagePath
                Reference = $reference
            })
        }
        if ($null -ne $directoryPreview) {
            foreach ($item in $directoryPreview.Items) {
                $manifestItems.Add([pscustomobject]@{
                    ProcessId = [int]$candidate.ProcessId
                    ParentDirectory = $parentDirectory
                    Item = $item
                })
            }
        }
    }

    $groups = @($groupsByKey.Values | ForEach-Object {
        [pscustomobject]@{
            DirectoryKey = $_.DirectoryKey
            ParentDirectory = $_.ParentDirectory
            Candidates = @($_.CandidateList.ToArray())
            References = @($_.ReferenceList.ToArray())
            DirectoryPreview = $_.DirectoryPreview
            PreviewStatus = $_.PreviewStatus
            PreviewMessage = $_.PreviewMessage
            ManifestPath = $_.ManifestPath
            ActionReportPath = $_.ActionReportPath
        }
    } | Sort-Object ParentDirectory)
    ConvertTo-Json -InputObject @($manifestItems.ToArray()) -Depth 10 | Set-Content -LiteralPath $manifestPath -Encoding UTF8
    return [pscustomobject]@{
        Groups = $groups
        EligibleCandidates = $eligibleCandidates
        NonEligibleCandidates = @($Candidates | Where-Object { -not $_.CandidateEligible -or -not $_.IdentityReadable })
        ManifestPath = $manifestPath
        ActionReportPath = $actionReportPath
        Cancelled = (Test-DefenderExceptionCheckCancellation)
    }
}

function Invoke-DefenderHighResourceCandidateGroupRemediation {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][object]$Group,
        [Parameter(Mandatory = $true)][object[]]$SelectedCandidates,
        [Parameter(Mandatory = $true)][AllowEmptyCollection()][object[]]$SelectedReferences,
        [Parameter(Mandatory = $true)][bool]$DeleteParentDirectory,
        [Parameter(Mandatory = $true)][string]$ToolRoot
    )

    $candidateResults = [System.Collections.Generic.List[object]]::new()
    $persistenceResults = [System.Collections.Generic.List[object]]::new()
    $directoryResult = $null
    if ($Group.PreviewStatus -ne 'Ready' -or $null -eq $Group.DirectoryPreview) {
        return [pscustomobject]@{ CandidateResults = @(); PersistenceResults = @(); DirectoryResult = $null; Status = 'Skipped'; Message = [string]$Group.PreviewMessage }
    }
    if (-not (Test-DefenderAdministrator)) {
        return [pscustomobject]@{ CandidateResults = @(); PersistenceResults = @(); DirectoryResult = $null; Status = 'Skipped'; Message = '当前权限只允许查看，不能执行异常应用处置。' }
    }

    $groupById = @{}
    foreach ($candidate in $Group.Candidates) { $groupById[[int]$candidate.ProcessId] = $candidate }
    $selectedById = @{}
    foreach ($candidate in $SelectedCandidates) {
        $processId = [int]$candidate.ProcessId
        if (-not $groupById.ContainsKey($processId)) {
            return [pscustomobject]@{ CandidateResults = @(); PersistenceResults = @(); DirectoryResult = $null; Status = 'Skipped'; Message = '所选进程不属于当前目录组。' }
        }
        $expected = $groupById[$processId]
        if ($candidate.StartTimeTicks -ne $expected.StartTimeTicks -or
            -not [string]::Equals([string]$candidate.ImagePath, [string]$expected.ImagePath, [StringComparison]::OrdinalIgnoreCase) -or
            $candidate.FileHash -ne $expected.FileHash) {
            return [pscustomobject]@{ CandidateResults = @(); PersistenceResults = @(); DirectoryResult = $null; Status = 'Skipped'; Message = '所选进程数据与本次扫描结果不一致。' }
        }
        $selectedById[$processId] = $expected
    }
    if ($selectedById.Count -eq 0) {
        return [pscustomobject]@{ CandidateResults = @(); PersistenceResults = @(); DirectoryResult = $null; Status = 'Skipped'; Message = '未选择异常候选。' }
    }

    $selectedReferencesById = @{}
    foreach ($selection in $SelectedReferences) {
        $processId = [int]$selection.CandidateProcessId
        if (-not $selectedById.ContainsKey($processId)) {
            return [pscustomobject]@{ CandidateResults = @(); PersistenceResults = @(); DirectoryResult = $null; Status = 'Skipped'; Message = '所选持久化引用不属于已选进程。' }
        }
        $expectedReference = @($Group.References | Where-Object {
                [int]$_.CandidateProcessId -eq $processId -and
                [string]::Equals([string]$_.Reference.Kind, [string]$selection.Reference.Kind, [StringComparison]::Ordinal) -and
                [string]::Equals([string]$_.Reference.Location, [string]$selection.Reference.Location, [StringComparison]::OrdinalIgnoreCase) -and
                [string]::Equals([string]$_.Reference.Fingerprint, [string]$selection.Reference.Fingerprint, [StringComparison]::Ordinal)
            } | Select-Object -First 1)
        if ($expectedReference.Count -eq 0) {
            return [pscustomobject]@{ CandidateResults = @(); PersistenceResults = @(); DirectoryResult = $null; Status = 'Skipped'; Message = '所选持久化引用与本次预览不一致。' }
        }
        if (-not $selectedReferencesById.ContainsKey($processId)) { $selectedReferencesById[$processId] = [System.Collections.Generic.List[object]]::new() }
        $selectedReferencesById[$processId].Add($expectedReference[0].Reference)
    }

    $stoppedIds = [System.Collections.Generic.List[int]]::new()
    $orderedCandidates = @($selectedById.Values)
    for ($candidateIndex = 0; $candidateIndex -lt $orderedCandidates.Count; $candidateIndex++) {
        $candidate = $orderedCandidates[$candidateIndex]
        if (Test-DefenderExceptionCheckCancellation) {
            for ($pendingIndex = $candidateIndex; $pendingIndex -lt $orderedCandidates.Count; $pendingIndex++) {
                $pendingCandidate = $orderedCandidates[$pendingIndex]
                $candidateResults.Add([pscustomobject]@{ ProcessId = [int]$pendingCandidate.ProcessId; Status = 'Cancelled'; Message = '用户请求取消，该候选尚未开始处置。' })
            }
            break
        }
        $stopResult = Stop-DefenderHighResourceProcess -Candidate $candidate -ToolRoot $ToolRoot
        $candidateResults.Add($stopResult)
        if ($stopResult.Status -eq 'Stopped') { $stoppedIds.Add([int]$candidate.ProcessId) }
        if ($stopResult.Status -eq 'Stopped' -and $selectedReferencesById.ContainsKey([int]$candidate.ProcessId)) {
            $referenceResults = @(Remove-DefenderPersistenceReferences -Candidate $candidate -References $selectedReferencesById[[int]$candidate.ProcessId].ToArray())
            foreach ($referenceResult in $referenceResults) {
                $referenceResult | Add-Member -NotePropertyName ProcessId -NotePropertyValue ([int]$candidate.ProcessId) -Force
                $persistenceResults.Add($referenceResult)
            }
        }
    }

    if ($DeleteParentDirectory) {
        $directoryAllowed = Test-DefenderHighResourceGroupDirectoryDeletionEligible -Group $Group -SelectedCandidates @($selectedById.Values) -StoppedProcessIds $stoppedIds.ToArray()
        if ($directoryAllowed -and -not (Test-DefenderExceptionCheckCancellation)) {
            $directoryResult = Remove-DefenderProcessParentDirectory -Preview $Group.DirectoryPreview -ToolRoot $ToolRoot -ConfirmedProcessIds $stoppedIds.ToArray()
        }
        else {
            $reason = if (Test-DefenderExceptionCheckCancellation) { '用户请求取消，未删除父目录。' } else { '必须选择并成功结束该目录组的全部异常候选，才允许删除整个父目录。' }
            $directoryResult = [pscustomobject]@{ Status = 'Skipped'; Message = $reason; Items = @() }
        }
    }

    $result = [pscustomobject]@{
        Directory = [string]$Group.ParentDirectory
        CandidateResults = @($candidateResults.ToArray())
        PersistenceResults = @($persistenceResults.ToArray())
        DirectoryResult = $directoryResult
        Status = 'Success'
        Message = '当前目录组处置完成。'
    }
    $directoryStatuses = if ($null -ne $result.DirectoryResult) { @($result.DirectoryResult.Status) } else { @() }
    $allStatuses = @($result.CandidateResults.Status) + @($result.PersistenceResults.Status) + $directoryStatuses
    if ($allStatuses | Where-Object { $_ -in @('Failed', 'Skipped', 'Cancelled', 'Partial') }) {
        $result.Status = if ($allStatuses -contains 'Cancelled') { 'Cancelled' } else { 'Partial' }
        $result.Message = '当前目录组处置部分完成；请查看逐项结果。普通删除后的文件数据可能仍可恢复。'
    }
    elseif ($DeleteParentDirectory) {
        $result.Message = '当前目录组处置完成。父目录使用普通删除，文件数据可能仍可恢复。'
    }

    $result | ConvertTo-Json -Depth 10 -Compress | Add-Content -LiteralPath $Group.ActionReportPath -Encoding UTF8
    foreach ($action in @($result.CandidateResults) + @($result.PersistenceResults) + @($result.DirectoryResult)) {
        if ($null -eq $action) { continue }
        $target = if ($action.PSObject.Properties['Location']) { $action.Location } elseif ($action.PSObject.Properties['Directory']) { $action.Directory } else { $action.ProcessId }
        Write-DefenderLog -Level $(if ($action.Status -in @('Failed', 'Skipped', 'Partial', 'Cancelled')) { 'WARN' } else { 'INFO' }) -Component 'ExceptionCheck' -Message ('处置结果：target={0} status={1} detail={2}' -f $target, $action.Status, $action.Message)
    }
    return $result
}

function Test-DefenderHighResourceGroupDirectoryDeletionEligible {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][object]$Group,
        [Parameter(Mandatory = $true)][object[]]$SelectedCandidates,
        [Parameter(Mandatory = $true)][int[]]$StoppedProcessIds
    )

    $eligibleIds = [System.Collections.Generic.HashSet[int]]::new()
    foreach ($candidate in @($Group.Candidates | Where-Object { $_.CandidateEligible -and $_.IdentityReadable })) {
        [void]$eligibleIds.Add([int]$candidate.ProcessId)
    }
    if ($eligibleIds.Count -eq 0) { return $false }

    $selectedIds = [System.Collections.Generic.HashSet[int]]::new()
    foreach ($candidate in $SelectedCandidates) {
        $processId = [int]$candidate.ProcessId
        if (-not $eligibleIds.Contains($processId)) { return $false }
        [void]$selectedIds.Add($processId)
    }
    if (-not $eligibleIds.SetEquals($selectedIds)) { return $false }

    $stoppedIds = [System.Collections.Generic.HashSet[int]]::new()
    foreach ($processId in $StoppedProcessIds) { [void]$stoppedIds.Add([int]$processId) }
    return $eligibleIds.SetEquals($stoppedIds)
}

function Invoke-DefenderHighResourceProcessCheck {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$ToolRoot, [string]$CancelFile)

    $script:ExceptionCheckCancelFile = $CancelFile
    $script:ExceptionCheckCancelled = $false

    $reportDirectory = Ensure-DefenderDirectory -Path (Join-Path $ToolRoot ('reports\' + (Get-Date -Format 'yyyyMMdd')))
    $manifestPath = Join-Path $reportDirectory ('ExceptionCheckManifest{0}.json' -f (Get-Date -Format 'yyyyMMddHHmmssfff'))
    Write-DefenderLog -Component 'ExceptionCheck' -Message '开始采样进程：CPU 40% / 15 秒或私有内存 20% 触发签名检查。'
    $candidates = @(Get-DefenderHighResourceCandidates)
    if (Test-DefenderExceptionCheckCancellation) {
        return New-DefenderResult -Component 'ExceptionCheck' -Status 'Partial' -Message '用户取消了异常应用检查；取消前没有执行处置。' -Data ([pscustomobject]@{ Candidates = @(); Actions = @(); Cancelled = $true })
    }
    foreach ($candidate in $candidates) {
        Write-DefenderLog -Component 'ExceptionCheck' -Message ('资源候选：pid={0} name={1} path={2} cpuPercent={3} privateBytes={4} signature={5}' -f $candidate.ProcessId, $candidate.Name, $candidate.ImagePath, $candidate.CpuPercent, $candidate.PrivateBytes, $candidate.SignatureStatus)
    }
    $eligible = @($candidates | Where-Object CandidateEligible)
    $previews = @()
    $actions = @()
    foreach ($candidate in $eligible) {
        if (Test-DefenderExceptionCheckCancellation) { break }
        try {
            $candidate | Add-Member -NotePropertyName PersistenceReferences -NotePropertyValue @(Get-DefenderPersistenceReferences -ImagePath $candidate.ImagePath) -Force
            $candidate | Add-Member -NotePropertyName DirectoryPreview -NotePropertyValue (Get-DefenderProcessDirectoryPreview -ImagePath $candidate.ImagePath -ToolRoot $ToolRoot) -Force
            $previews += $candidate
        }
        catch {
            Write-DefenderLog -Level WARN -Component 'ExceptionCheck' -Message ('候选无法创建清理预览，仅报告：pid={0} reason={1}' -f $candidate.ProcessId, $_.Exception.Message)
            $actions += [pscustomobject]@{ ProcessId = $candidate.ProcessId; Status = 'Skipped'; Message = ('无法安全生成预览：' + $_.Exception.Message) }
        }
    }
    if (Test-DefenderExceptionCheckCancellation) {
        return New-DefenderResult -Component 'ExceptionCheck' -Status 'Partial' -Message '用户取消了异常应用检查；取消前没有执行处置。' -Data ([pscustomobject]@{ Candidates = $candidates; Actions = $actions; Cancelled = $true })
    }
    $previews | ForEach-Object { $_.DirectoryPreview.Items } | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $manifestPath -Encoding UTF8
    if (-not (Test-DefenderAdministrator)) {
        foreach ($candidate in $previews) { Write-DefenderLog -Component 'ExceptionCheck' -Message ('检测到签名异常进程，当前权限仅报告：pid={0} path={1} signature={2}' -f $candidate.ProcessId, $candidate.ImagePath, $candidate.SignatureStatus) }
        return New-DefenderResult -Component 'ExceptionCheck' -Status 'Partial' -Message '已完成只读检查；当前权限不足以确认或执行处置。' -Data ([pscustomobject]@{ Candidates = $candidates; ManifestPath = $manifestPath })
    }

    $groups = @($previews | Group-Object { Get-ComparableDefenderPath -Path $_.DirectoryPreview.ParentDirectory })
    $cancelRemaining = $false
    foreach ($group in $groups) {
        if ($cancelRemaining -or (Test-DefenderExceptionCheckCancellation)) { $cancelRemaining = $true; break }
        $groupCandidates = @($group.Group)
        $references = @($groupCandidates | ForEach-Object { $_.PersistenceReferences } | Group-Object { '{0}|{1}' -f $_.Kind, $_.Location } | ForEach-Object { $_.Group[0] })
        $preview = $groupCandidates[0].DirectoryPreview
        foreach ($mixedTask in @($references | Where-Object { $_.Kind -eq 'ScheduledTask' -and -not $_.AllActionsMatch })) {
            $actions += [pscustomobject]@{ Location = $mixedTask.Location; Status = 'Skipped'; Message = '计划任务包含其他动作，仅报告不删除。' }
        }
        if ($preview.IsProtected) {
            $actions += [pscustomobject]@{ Directory = $preview.ParentDirectory; Status = 'Skipped'; Message = '目标父目录属于保护路径，未执行处置。' }
            continue
        }
        $decision = Confirm-DefenderProcessRemediation -Candidates $groupCandidates -References $references -DirectoryPreview $preview -ManifestPath $manifestPath -ToolRoot $ToolRoot
        if ($decision -eq 'Cancel') { $cancelRemaining = $true; break }
        if ($decision -ne 'Yes') { $actions += [pscustomobject]@{ Directory = $preview.ParentDirectory; Status = 'Declined' }; continue }
        $stoppedIds = @()
        $allStopped = $true
        foreach ($candidate in $groupCandidates) {
            if (Test-DefenderExceptionCheckCancellation) { $cancelRemaining = $true; $allStopped = $false; break }
            $stopResult = Stop-DefenderHighResourceProcess -Candidate $candidate -ToolRoot $ToolRoot
            $actions += $stopResult
            if ($stopResult.Status -eq 'Stopped') { $stoppedIds += [int]$candidate.ProcessId } else { $allStopped = $false }
        }
        if ($stoppedIds.Count -gt 0 -and -not (Test-DefenderExceptionCheckCancellation)) {
            $stoppedReferences = @($groupCandidates | Where-Object { $_.ProcessId -in $stoppedIds } | ForEach-Object { $_.PersistenceReferences } | Group-Object { '{0}|{1}' -f $_.Kind, $_.Location } | ForEach-Object { $_.Group[0] })
            $actionableReferences = @($stoppedReferences | Where-Object { $_.Kind -ne 'ScheduledTask' -or $_.AllActionsMatch })
            $actions += @(Remove-DefenderPersistenceReferences -Candidate $groupCandidates[0] -References $actionableReferences)
        }
        if ($allStopped -and $stoppedIds.Count -eq $groupCandidates.Count) {
            $deleteResult = Remove-DefenderProcessParentDirectory -Preview $preview -ToolRoot $ToolRoot -ConfirmedProcessIds $stoppedIds
            $actions += $deleteResult
            foreach ($itemResult in $deleteResult.Items) {
                Write-DefenderLog -Level $(if ($itemResult.Status -in @('Failed', 'Cancelled')) { 'WARN' } else { 'INFO' }) -Component 'ExceptionCheck' -Message ('目录项目结果：path={0} status={1} detail={2}' -f $itemResult.Path, $itemResult.Status, $itemResult.Message)
            }
        }
        else { $actions += [pscustomobject]@{ Directory = $preview.ParentDirectory; Status = 'Skipped'; Message = '组内进程未全部成功结束，保留父目录。' } }
    }
    $allData = [pscustomobject]@{ Candidates = $candidates; Actions = $actions; ManifestPath = $manifestPath; NormalDeletionMayBeRecoverable = $true; Cancelled = $cancelRemaining }
    foreach ($action in $actions) {
        $target = if ($action.PSObject.Properties['Location']) { $action.Location } elseif ($action.PSObject.Properties['Directory']) { $action.Directory } else { $action.ProcessId }
        Write-DefenderLog -Level $(if ($action.Status -in @('Failed', 'Skipped', 'Partial')) { 'WARN' } else { 'INFO' }) -Component 'ExceptionCheck' -Message ('处置结果：target={0} status={1} detail={2}' -f $target, $action.Status, $action.Message)
    }
    $partial = $cancelRemaining -or @($actions | Where-Object { $_.Status -in @('Skipped', 'Failed', 'Partial') }).Count -gt 0
    $status = if ($partial) { 'Partial' } else { 'Success' }
    $message = if ($partial) { '检查或处置部分完成；请查看明细报告。普通删除后的文件数据可能仍可恢复。' } else { '异常应用检查完成。普通删除后的文件数据可能仍可恢复。' }
    return New-DefenderResult -Component 'ExceptionCheck' -Status $status -Message $message -Data $allData
}

Export-ModuleMember -Function Get-DefenderProcessSnapshot, Get-DefenderHighResourceCandidates, Get-DefenderProcessAuthenticodeState, Get-DefenderPersistenceReferences, Get-DefenderProcessDirectoryPreview, Test-DefenderProcessDirectoryUnchanged, Stop-DefenderHighResourceProcess, Remove-DefenderPersistenceReferences, Remove-DefenderProcessParentDirectory, Start-DefenderHighResourceCandidateScan, Get-DefenderHighResourceCandidateGroupPreviews, Invoke-DefenderHighResourceCandidateGroupRemediation, Test-DefenderHighResourceGroupDirectoryDeletionEligible, Invoke-DefenderHighResourceProcessCheck
