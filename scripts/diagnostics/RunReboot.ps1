$ErrorActionPreference = 'Continue'
$out = @()
$out += "Identity: $([Security.Principal.WindowsIdentity]::GetCurrent().Name)"
try {
  $action = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument '-NoProfile -ExecutionPolicy Bypass -File E:\Desktop\defender\build\out\_reboot-reenable.ps1'
  $principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
  $task = Register-ScheduledTask -TaskName 'DSHReboot' -Action $action -Principal $principal -Force
  $out += "REGISTER_OK: $($task.TaskName) State=$($task.State)"
} catch {
  $out += "REGISTER_ERROR: $($_.Exception.GetType().FullName) :: $($_.Exception.Message)"
}
try {
  Start-ScheduledTask -TaskName 'DSHReboot'
  $out += "START_OK at $(Get-Date -Format o)"
} catch {
  $out += "START_ERROR: $($_.Exception.Message)"
}
$out | Out-File -LiteralPath 'E:\Desktop\defender\build\out\_run-reboot.log' -Encoding UTF8