$ErrorActionPreference = 'Continue'
$log = 'E:\Desktop\defender\build\out\_reenable2-result.txt'
$out = @()
$out += "START: $(Get-Date -Format o)"

# Clear legacy disable flags under HKLM\SOFTWARE\Microsoft\Windows Defender
$wdKey = 'HKLM:\SOFTWARE\Microsoft\Windows Defender'
foreach ($name in 'DisableAntiSpyware','DisableAntiVirus') {
  try {
    $v = (Get-ItemProperty -Path $wdKey -Name $name -ErrorAction Stop).$name
    $out += "${name}: before=$v"
    try {
      Remove-ItemProperty -Path $wdKey -Name $name -ErrorAction Stop
      $out += "${name}: DELETED"
    } catch {
      Set-ItemProperty -Path $wdKey -Name $name -Value 0 -ErrorAction Stop
      $out += "${name}: delete-failed($($_.Exception.Message)) -> set 0"
    }
  } catch {
    $out += "${name}: absent"
  }
}

# Also ensure no DisableRealtimeMonitoring policy remains
$rtp = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows Defender\Real-Time Protection'
$v2 = (Get-ItemProperty -Path $rtp -Name DisableRealtimeMonitoring -ErrorAction SilentlyContinue).DisableRealtimeMonitoring
$out += "Policy DisableRealtimeMonitoring now: $(if ($null -eq $v2) {'absent'} else {$v2})"

# Start services
foreach ($svc in 'WinDefend','WdNisSvc') {
  try {
    Start-Service -Name $svc -ErrorAction Stop
    $out += "STARTED ${svc}"
  } catch {
    $out += "START ${svc} ERROR: $($_.Exception.Message)"
  }
}
Start-Sleep -Seconds 8

foreach ($svc in 'WinDefend','WdNisSvc','WdFilter') {
  $s = Get-Service -Name $svc -ErrorAction SilentlyContinue
  $out += "SVC ${svc}: Status=$($s.Status)"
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
} catch {
  $out += "STATUS ERROR: $($_.Exception.Message)"
}

# Recent Defender event log (why it stops)
$out += "--- WinDefend/MsMpEng events (last 15m) ---"
try {
  $ev = Get-WinEvent -FilterHashtable @{LogName='System'; StartTime=(Get-Date).AddMinutes(-15)} -ErrorAction Stop |
        Where-Object { $_.ProviderName -match 'Defender|MsMpEng|Security' -or $_.Message -match 'WinDefend|MsMpEng|Defender' } |
        Select-Object -First 12
  foreach ($e in $ev) {
    $out += "[$($e.TimeCreated.ToString('HH:mm:ss'))] $($e.ProviderName) id=$($e.Id): $($e.Message -replace "`r`n",' ')"
  }
} catch {
  $out += "EVENTLOG ERROR: $($_.Exception.Message)"
}

$out += "END: $(Get-Date -Format o)"
$out | Set-Content -LiteralPath $log -Encoding UTF8
