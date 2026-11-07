$ErrorActionPreference = 'Continue'
$log = 'E:\Desktop\defender\build\out\_run-as-system-result.txt'
$out = @()
$out += "START: $(Get-Date -Format o)"

Remove-Item 'E:\Desktop\defender\build\out\_fix-as-system-result.txt' -ErrorAction SilentlyContinue

try {
  $action = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument '-NoProfile -ExecutionPolicy Bypass -File E:\Desktop\defender\build\out\_fix-as-system.ps1'
  $principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
  $task = Register-ScheduledTask -TaskName 'DSHDefenderFix' -Action $action -Principal $principal -Force
  $out += "TASK_REGISTERED: $($task.TaskName)"
} catch {
  $out += "TASK_REGISTER ERROR: $($_.Exception.Message)"
}

try {
  Start-ScheduledTask -TaskName 'DSHDefenderFix'
  $out += "TASK_STARTED"
} catch {
  $out += "TASK_START ERROR: $($_.Exception.Message)"
}

# Wait for result file
$deadline = (Get-Date).AddSeconds(120)
while (-not (Test-Path 'E:\Desktop\defender\build\out\_fix-as-system-result.txt') -and (Get-Date) -lt $deadline) {
  Start-Sleep -Seconds 2
}

if (Test-Path 'E:\Desktop\defender\build\out\_fix-as-system-result.txt') {
  $out += "--- SYSTEM RESULT ---"
  $out += (Get-Content 'E:\Desktop\defender\build\out\_fix-as-system-result.txt')
} else {
  $out += "SYSTEM RESULT FILE MISSING (timeout)"
  # Check task state
  $t = Get-ScheduledTask -TaskName 'DSHDefenderFix' -ErrorAction SilentlyContinue
  $out += "Task state: $($t.State)"
  $info = Get-ScheduledTaskInfo -TaskName 'DSHDefenderFix' -ErrorAction SilentlyContinue
  $out += "LastRunTime: $($info.LastRunTime) LastTaskResult: $($info.LastTaskResult)"
}

# Cleanup
Unregister-ScheduledTask -TaskName 'DSHDefenderFix' -Confirm:$false -ErrorAction SilentlyContinue
$out += "TASK_CLEANUP_DONE"

$out += "END: $(Get-Date -Format o)"
$out | Set-Content -LiteralPath $log -Encoding UTF8
