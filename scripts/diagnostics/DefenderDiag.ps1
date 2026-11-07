$ErrorActionPreference = 'Continue'
$log = 'E:\Desktop\defender\build\out\_defender-diag.txt'
$out = @()
$out += "START: $(Get-Date -Format o)"

# Services
foreach ($svc in 'WinDefend','WdNisSvc','SecurityHealthService','WdFilter','wscsvc') {
  try {
    $s = Get-Service -Name $svc -ErrorAction Stop
    $out += "SVC ${svc}: Status=$($s.Status) StartType=$($s.StartType)"
  } catch {
    $out += "SVC ${svc}: NOT-FOUND: $($_.Exception.Message)"
  }
}

# sc qc WinDefend (start config + dependencies)
$out += "--- sc qc WinDefend ---"
$out += (sc.exe qc WinDefend 2>&1 | Out-String).Trim()

# Registry: WinDefend service Start value
$startVal = Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Services\WinDefend' -ErrorAction SilentlyContinue
$out += "WinDefend Service Start DWORD: $($startVal.Start)"

# Policies branch (all values recursive)
$out += "--- Policies\Microsoft\Windows Defender (recursive) ---"
$base = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows Defender'
$out += (Get-ChildItem $base -Recurse -ErrorAction SilentlyContinue | ForEach-Object {
  $p = $_.PSPath
  $vals = Get-ItemProperty $p -ErrorAction SilentlyContinue
  $names = $vals.PSObject.Properties | Where-Object { $_.Name -notmatch '^PS' } | ForEach-Object { "$($_.Name)=$($_.Value)" }
  "$($_.Name): $($names -join ', ')"
}) -join "`n"

# Non-policy Defender key: DisableAntiSpyware / DisableAntiVirus / DisableRealtimeMonitoring
$out += "--- HKLM\SOFTWARE\Microsoft\Windows Defender (key values) ---"
$wd = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender' -ErrorAction SilentlyContinue
$wdNames = $wd.PSObject.Properties | Where-Object { $_.Name -notmatch '^PS' } | ForEach-Object { "$($_.Name)=$($_.Value)" }
$out += ($wdNames -join ', ')

$rtp = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender\Real-Time Protection' -ErrorAction SilentlyContinue
$rtpNames = $rtp.PSObject.Properties | Where-Object { $_.Name -notmatch '^PS' } | ForEach-Object { "$($_.Name)=$($_.Value)" }
$out += "RTP key values: $($rtpNames -join ', ')"

# Get-MpPreference (DisableRealtimeMonitoring, DisableAntiSpyware)
$out += "--- Get-MpPreference ---"
try {
  $mp = Get-MpPreference -ErrorAction Stop
  $out += "DisableRealtimeMonitoring: $($mp.DisableRealtimeMonitoring)"
  $out += "DisableAntiSpyware: $($mp.DisableAntiSpyware)"
  $out += "DisableBehaviorMonitoring: $($mp.DisableBehaviorMonitoring)"
  $out += "DisableOnAccessProtection: $($mp.DisableOnAccessProtection)"
} catch {
  $out += "Get-MpPreference ERROR: $($_.Exception.Message)"
}

# Get-MpComputerStatus (fresh)
$out += "--- Get-MpComputerStatus ---"
try {
  $st = Get-MpComputerStatus -ErrorAction Stop
  $out += "AMServiceEnabled=$($st.AMServiceEnabled) AntivirusEnabled=$($st.AntivirusEnabled) RTP=$($st.RealTimeProtectionEnabled) SigVer=$($st.AntivirusSignatureVersion) SigAge=$($st.AntivirusSignatureAge) AMServiceVersion=$($st.AMServiceVersion)"
} catch {
  $out += "Get-MpComputerStatus ERROR: $($_.Exception.Message)"
}

$out += "END: $(Get-Date -Format o)"
$out | Set-Content -LiteralPath $log -Encoding UTF8
