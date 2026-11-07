$ErrorActionPreference = 'Continue'
$log = 'E:\Desktop\defender\build\out\_reenable-full-result.txt'
$out = @()
$out += "START: $(Get-Date -Format o)"
$out += "Identity: $([Security.Principal.WindowsIdentity]::GetCurrent().Name)"

# 1. Disable Tamper Protection (SYSTEM has FullControl)
foreach ($name in 'TamperProtection','TamperProtectionSource') {
  try {
    $v = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender\Features' -Name $name -ErrorAction Stop).$name
    $out += "${name}: before=$v"
    Set-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender\Features' -Name $name -Value 0 -ErrorAction Stop
    $out += "${name}: set-to-0 OK"
  } catch {
    $out += "${name}: ERROR: $($_.Exception.Message)"
  }
}

# 2. Delete legacy disable flags
foreach ($name in 'DisableAntiSpyware','DisableAntiVirus') {
  try {
    $v = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender' -Name $name -ErrorAction Stop).$name
    $out += "${name}: before=$v"
    Remove-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender' -Name $name -ErrorAction Stop
    $out += "${name}: DELETED"
  } catch {
    $out += "${name}: ERROR: $($_.Exception.Message)"
  }
}

# 3. Reset ELAM driver start types (0=Boot)
foreach ($d in @(@{n='WdBoot';s=0},@{n='WdFilter';s=0},@{n='WdNisDrv';s=3})) {
  try {
    Set-ItemProperty "HKLM:\SYSTEM\CurrentControlSet\Services\$($d.n)" -Name Start -Value $d.s -Type DWord -ErrorAction Stop
    $out += "$($d.n) Start -> $($d.s)"
  } catch {
    $out += "$($d.n) Start ERROR: $($_.Exception.Message)"
  }
}

# 4. Start services
foreach ($svc in 'WinDefend','WdNisSvc') {
  try { Start-Service $svc -ErrorAction Stop; $out += "STARTED ${svc}" }
  catch { $out += "START ${svc} ERROR: $($_.Exception.Message)" }
}
Start-Sleep -Seconds 15

# 5. Report status
foreach ($svc in 'WinDefend','WdNisSvc','WdFilter','WdBoot','MDCoreSvc') {
  $s = Get-Service $svc -ErrorAction SilentlyContinue
  $out += "SVC ${svc}: $($s.Status)"
}
try {
  $st = Get-MpComputerStatus -ErrorAction Stop
  $out += "STATUS: AMServiceEnabled=$($st.AMServiceEnabled) AntivirusEnabled=$($st.AntivirusEnabled) RTP=$($st.RealTimeProtectionEnabled) SigVer=$($st.AntivirusSignatureVersion) SigAge=$($st.AntivirusSignatureAge)"
} catch { $out += "STATUS ERROR: $($_.Exception.Message)" }

$out += "END: $(Get-Date -Format o)"
$out | Set-Content $log -Encoding UTF8
