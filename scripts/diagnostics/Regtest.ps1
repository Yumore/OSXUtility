$ErrorActionPreference = 'Continue'
$out = @()
$out += "Identity: $([Security.Principal.WindowsIdentity]::GetCurrent().Name)"
try {
  $action = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument '-NoProfile -ExecutionPolicy Bypass -Command "Set-Content -LiteralPath E:\Desktop\defender\build\out\_regtest-ran.txt -Value OK"'
  $principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
  $task = Register-ScheduledTask -TaskName 'DSHRegTest' -Action $action -Principal $principal -Force
  $out += "REGISTER_OK: $($task.TaskName) State=$($task.State)"
} catch {
  $out += "REGISTER_ERROR: $($_.Exception.GetType().FullName) :: $($_.Exception.Message)"
}
$t = Get-ScheduledTask -TaskName 'DSHRegTest' -ErrorAction SilentlyContinue
$out += "EXISTS_AFTER: $([bool]$t) State=$($t.State)"
if ($t) {
  try { Start-ScheduledTask -TaskName 'DSHRegTest'; $out += "STARTED" } catch { $out += "START_ERROR: $($_.Exception.Message)" }
  Start-Sleep -Seconds 5
  $out += "RAN_FILE_EXISTS: $(Test-Path 'E:\Desktop\defender\build\out\_regtest-ran.txt')"
  $info = Get-ScheduledTaskInfo -TaskName 'DSHRegTest' -ErrorAction SilentlyContinue
  $out += "LastRunTime=$($info.LastRunTime) LastTaskResult=0x$('{0:X}' -f $info.LastTaskResult)"
  Unregister-ScheduledTask -TaskName 'DSHRegTest' -Confirm:$false -ErrorAction SilentlyContinue
  $out += "CLEANED_UP"
}
$out | Out-File 'E:\Desktop\defender\build\out\_regtest.log' -Encoding UTF8