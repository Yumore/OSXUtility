$ErrorActionPreference = 'Continue'
$log = 'E:\Desktop\defender\build\out\_run-final-result.txt'
$out = @()
$out += "START: $(Get-Date -Format o)"
Remove-Item 'E:\Desktop\defender\build\out\_reenable-final-result.txt' -ErrorAction SilentlyContinue

try {
  $action = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument '-NoProfile -ExecutionPolicy Bypass -File E:\Desktop\defender\build\out\_reenable-final.ps1'
  $principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
  $task = Register-ScheduledTask -TaskName 'DSHDefenderFinal' -Action $action -Principal $principal -Force
  $out += "TASK_REGISTERED"
} catch { $out += "TASK_REGISTER ERROR: $($_.Exception.Message)" }

try { Start-ScheduledTask -TaskName 'DSHDefenderFinal'; $out += "TASK_STARTED" }
catch { $out += "TASK_START ERROR: $($_.Exception.Message)" }

$deadline = (Get-Date).AddSeconds(180)
while (-not (Test-Path 'E:\Desktop\defender\build\out\_reenable-final-result.txt') -and (Get-Date) -lt $deadline) {
  Start-Sleep -Seconds 2
}
if (Test-Path 'E:\Desktop\defender\build\out\_reenable-final-result.txt') {
  $out += "--- SYSTEM RESULT ---"
  $out += (Get-Content 'E:\Desktop\defender\build\out\_reenable-final-result.txt')
} else {
  $out += "SYSTEM RESULT FILE MISSING (timeout)"
  $info = Get-ScheduledTaskInfo -TaskName 'DSHDefenderFinal' -ErrorAction SilentlyContinue
  $out += "LastRunTime: $($info.LastRunTime) LastTaskResult: $($info.LastTaskResult)"
}
Unregister-ScheduledTask -TaskName 'DSHDefenderFinal' -Confirm:$false -ErrorAction SilentlyContinue
$out += "END: $(Get-Date -Format o)"
$out | Set-Content -LiteralPath $log -Encoding UTF8
