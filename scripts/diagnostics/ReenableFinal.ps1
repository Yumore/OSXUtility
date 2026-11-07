$ErrorActionPreference = 'Continue'
$log = 'E:\Desktop\defender\build\out\_reenable-final-result.txt'
$out = @()
$out += "START: $(Get-Date -Format o)"
$out += "Identity: $([Security.Principal.WindowsIdentity]::GetCurrent().Name)"

# 0. Stop Core Service remediation (the re-applier) so changes stick
foreach ($name in 'MdEnableCoreSvcRemediation') {
  try {
    $v = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender\CoreService' -Name $name -ErrorAction Stop).$name
    $out += "${name}: before=$v"
    Set-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender\CoreService' -Name $name -Value 0 -Type DWord -ErrorAction Stop
    $out += "${name}: set-0 OK"
  } catch { $out += "${name}: ERROR $($_.Exception.Message)" }
}

# 1. Reset product type out of MDE mode (2 -> 1 standard AV)
try {
  Set-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender' -Name ProductType -Value 1 -Type DWord -ErrorAction Stop
  $out += "ProductType -> 1"
} catch { $out += "ProductType ERROR: $($_.Exception.Message)" }

# 2. Tamper Protection off
foreach ($name in 'TamperProtection','TamperProtectionSource') {
  try {
    Set-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender\Features' -Name $name -Value 0 -Type DWord -ErrorAction Stop
    $out += "${name} -> 0"
  } catch { $out += "${name} ERROR: $($_.Exception.Message)" }
}

# 3. Delete legacy disable flags
foreach ($name in 'DisableAntiSpyware','DisableAntiVirus') {
  try {
    Remove-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender' -Name $name -ErrorAction Stop
    $out += "${name} DELETED"
  } catch { $out += "${name} ERROR: $($_.Exception.Message)" }
}

# 4. Reset ELAM drivers to Boot + service start types
Set-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Services\WdBoot' -Name Start -Value 0 -Type DWord -ErrorAction SilentlyContinue
Set-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Services\WdFilter' -Name Start -Value 0 -Type DWord -ErrorAction SilentlyContinue
Set-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Services\WdNisDrv' -Name Start -Value 3 -Type DWord -ErrorAction SilentlyContinue
Set-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Services\WinDefend' -Name Start -Value 2 -Type DWord -ErrorAction SilentlyContinue
$out += "drivers: WdBoot=0 WdFilter=0 WdNisDrv=3 WinDefend=2"

# 5. Start services
foreach ($svc in 'WinDefend','WdNisSvc') {
  try { Start-Service $svc -ErrorAction Stop; $out += "STARTED ${svc}" }
  catch { $out += "START ${svc}: $($_.Exception.Message)" }
}
Start-Sleep -Seconds 20

# 6. Signature update (best effort)
$mp = 'C:\ProgramData\Microsoft\Windows Defender\Platform'
$dirs = @(Get-ChildItem $mp -Directory -ErrorAction SilentlyContinue | Sort-Object Name -Descending)
if ($dirs.Count -gt 0) {
  $mpcmd = Join-Path $dirs[0].FullName 'MpCmdRun.exe'
  $out += "MpCmdRun: $mpcmd"
  $su = & $mpcmd -SignatureUpdate 2>&1 | Out-String
  $out += "SignatureUpdate exit=$LASTEXITCODE"
  $out += ($su.Trim() -split "`r?`n" | Select-Object -Last 4)
} else { $out += "MpCmdRun NOT FOUND" }

# 7. Report
Start-Sleep -Seconds 5
foreach ($svc in 'WinDefend','WdNisSvc','WdFilter','MDCoreSvc') {
  $out += "SVC ${svc}: $((Get-Service $svc -ErrorAction SilentlyContinue).Status)"
}
try {
  $st = Get-MpComputerStatus -ErrorAction Stop
  $out += "STATUS: AMServiceEnabled=$($st.AMServiceEnabled) AntivirusEnabled=$($st.AntivirusEnabled) RTP=$($st.RealTimeProtectionEnabled) SigVer=[$($st.AntivirusSignatureVersion)] SigAge=$($st.AntivirusSignatureAge) TamperProtected=$($st.IsTamperProtected)"
} catch { $out += "STATUS ERROR: $($_.Exception.Message)" }
$out += "END: $(Get-Date -Format o)"
$out | Set-Content $log -Encoding UTF8
