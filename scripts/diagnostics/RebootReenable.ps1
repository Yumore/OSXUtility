$ErrorActionPreference = 'Continue'
$log = 'E:\Desktop\defender\build\out\_reboot-reenable.log'
$out = @()
function Flush { $out | Set-Content -LiteralPath $log -Encoding UTF8 }

$out += "START: $(Get-Date -Format o)"
$out += "Identity: $([Security.Principal.WindowsIdentity]::GetCurrent().Name)"
Flush

# 1. Stop Defender services (already stopped after rollback; no-op if so)
foreach ($svc in 'WinDefend','WdNisSvc','MDCoreSvc') {
  $out += "STOPPING ${svc}..."
  Flush
  try { Stop-Service $svc -Force -ErrorAction Stop; $out += "STOPPED ${svc}" }
  catch { $out += "STOP ${svc}: $($_.Exception.Message)" }
  Flush
}

# 2. Registry changes
$out += "SETTING registry..."
Flush
Set-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender\CoreService' -Name MdEnableCoreSvcRemediation -Value 0 -Type DWord -ErrorAction SilentlyContinue
Set-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender' -Name ProductType -Value 1 -Type DWord -ErrorAction SilentlyContinue
Set-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender\Features' -Name TamperProtection -Value 0 -Type DWord -ErrorAction SilentlyContinue
Set-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender\Features' -Name TamperProtectionSource -Value 0 -Type DWord -ErrorAction SilentlyContinue
Remove-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender' -Name DisableAntiSpyware -ErrorAction SilentlyContinue
Remove-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender' -Name DisableAntiVirus -ErrorAction SilentlyContinue
Set-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Services\WdBoot' -Name Start -Value 0 -Type DWord -ErrorAction SilentlyContinue
Set-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Services\WdFilter' -Name Start -Value 0 -Type DWord -ErrorAction SilentlyContinue
Set-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Services\WdNisDrv' -Name Start -Value 3 -Type DWord -ErrorAction SilentlyContinue
Set-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Services\WinDefend' -Name Start -Value 2 -Type DWord -ErrorAction SilentlyContinue
$out += "REGISTRY DONE"
Flush

# 3. Verify
$out += "VERIFY: Remediation=$((Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender\CoreService' -Name MdEnableCoreSvcRemediation).MdEnableCoreSvcRemediation) ProductType=$((Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender' -Name ProductType).ProductType) TP=$((Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender\Features' -Name TamperProtection).TamperProtection) DisableAS=$((Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender' -Name DisableAntiSpyware -EA SilentlyContinue).DisableAntiSpyware) WdBoot=$((Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Services\WdBoot' -Name Start).Start) WinDefend=$((Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Services\WinDefend' -Name Start).Start)"
Flush

# 4. Register post-reboot check
$out += "REGISTERING post-reboot check..."
Flush
try {
  $action = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument '-NoProfile -ExecutionPolicy Bypass -File E:\Desktop\defender\build\out\_post-reboot-check.ps1'
  $trigger = New-ScheduledTaskTrigger -AtStartup
  $principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
  Register-ScheduledTask -TaskName 'DSHPostRebootCheck' -Action $action -Trigger $trigger -Principal $principal -Force | Out-Null
  $out += "POST_REBOOT_CHECK_REGISTERED"
} catch { $out += "POST_REBOOT_REGISTER ERROR: $($_.Exception.Message)" }
Flush

# 5. Reboot
$out += "REBOOTING NOW: $(Get-Date -Format o)"
Flush
shutdown.exe /r /t 3 /f /c "Defender re-enable (DSH)"
$out += "shutdown exit=$LASTEXITCODE"
Flush