$ErrorActionPreference = 'Continue'
$log = 'E:\Desktop\defender\build\out\_run-full-result.txt'
$out = @()
$out += "START: $(Get-Date -Format o)"

Remove-Item 'E:\Desktop\defender\build\out\_reenable-full-result.txt' -ErrorAction SilentlyContinue

try {
  $action = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument '-NoProfile -ExecutionPolicy Bypass -File E:\Desktop\defender\build\out\_reenable-full.ps1'
  $principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
  $task = Register-ScheduledTask -TaskName 'DSHDefenderFull' -Action $action -Principal $principal -Force
  $out += "TASK_REGISTERED: $($task.TaskName)"
} catch {
  $out += "TASK_REGISTER ERROR: $($_.Exception.Message)"
}

try {
  Start-ScheduledTask -TaskName 'DSHDefenderFull'
  $out += "TASK_STARTED"
} catch {
  $out += "TASK_START ERROR: $($_.Exception.Message)"
}

# Wait for result file
$deadline = (Get-Date).AddSeconds(120)
while (-not (Test-Path 'E:\Desktop\defender\build\out\_reenable-full-result.txt') -and (Get-Date) -lt $deadline) {
  Start-Sleep -Seconds 2
}

if (Test-Path 'E:\Desktop\defender\build\out\_reenable-full-result.txt') {
  $out += "--- SYSTEM RESULT ---"
  $out += (Get-Content 'E:\Desktop\defender\build\out\_reenable-full-result.txt')
} else {
  $out += "SYSTEM RESULT FILE MISSING (timeout)"
  $t = Get-ScheduledTask -TaskName 'DSHDefenderFull' -ErrorAction SilentlyContinue
  $out += "Task state: $($t.State)"
  $info = Get-ScheduledTaskInfo -TaskName 'DSHDefenderFull' -ErrorAction SilentlyContinue
  $out += "LastRunTime: $($info.LastRunTime) LastTaskResult: $($info.LastTaskResult)"
}

# Cleanup
Unregister-ScheduledTask -TaskName 'DSHDefenderFull' -Confirm:$false -ErrorAction SilentlyContinue
$out += "TASK_CLEANUP_DONE"

$out += "END: $(Get-Date -Format o)"
$out | Set-Content -LiteralPath $log -Encoding UTF8
