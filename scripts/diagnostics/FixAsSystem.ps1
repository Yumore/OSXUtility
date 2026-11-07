$ErrorActionPreference = 'Continue'
$log = 'E:\Desktop\defender\build\out\_fix-as-system-result.txt'
$out = @()
$out += "START: $(Get-Date -Format o)"
$out += "Identity: $([Security.Principal.WindowsIdentity]::GetCurrent().Name)"

# Delete legacy disable flags (SYSTEM has FullControl)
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

# Confirm values gone
$wd = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender' -ErrorAction SilentlyContinue
$out += "DisableAntiSpyware now: $($wd.DisableAntiSpyware)"
$out += "DisableAntiVirus now: $($wd.DisableAntiVirus)"

# Start services
foreach ($svc in 'WinDefend','WdNisSvc') {
  try { Start-Service $svc -ErrorAction Stop; $out += "STARTED ${svc}" }
  catch { $out += "START ${svc} ERROR: $($_.Exception.Message)" }
}
Start-Sleep -Seconds 10
foreach ($svc in 'WinDefend','WdNisSvc','WdFilter') {
  $s = Get-Service $svc -ErrorAction SilentlyContinue
  $out += "SVC ${svc}: $($s.Status)"
}

# Signature update
$mp = 'C:\ProgramData\Microsoft\Windows Defender\Platform'
$latest = Get-ChildItem $mp -Directory | Sort-Object Name -Descending | Select-Object -First 1
$mpcmd = Join-Path $latest.FullName 'MpCmdRun.exe'
$sig = & $mpcmd -SignatureUpdate 2>&1
$out += "SIGUPDATE_EXIT: $LASTEXITCODE"
$out += "SIGUPDATE: $sig"

# Status
try {
  $st = Get-MpComputerStatus -ErrorAction Stop
  $out += "STATUS: AMServiceEnabled=$($st.AMServiceEnabled) AntivirusEnabled=$($st.AntivirusEnabled) RTP=$($st.RealTimeProtectionEnabled) SigVer=$($st.AntivirusSignatureVersion) SigAge=$($st.AntivirusSignatureAge) AMServiceVersion=$($st.AMServiceVersion)"
} catch { $out += "STATUS ERROR: $($_.Exception.Message)" }

$out += "END: $(Get-Date -Format o)"
$out | Set-Content $log -Encoding UTF8
