$ErrorActionPreference = 'Continue'
$log = 'E:\Desktop\defender\build\out\_post-reboot-check.txt'
# Give Defender time to initialize after boot
Start-Sleep -Seconds 90
$out = @()
$out += "POST-REBOOT CHECK: $(Get-Date -Format o)"
$out += "Identity: $([Security.Principal.WindowsIdentity]::GetCurrent().Name)"
$out += "--- registry ---"
$out += "Remediation=$((Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender\CoreService' -Name MdEnableCoreSvcRemediation -EA SilentlyContinue).MdEnableCoreSvcRemediation)"
$out += "ProductType=$((Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender' -Name ProductType -EA SilentlyContinue).ProductType)"
$out += "TamperProtection=$((Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender\Features' -Name TamperProtection -EA SilentlyContinue).TamperProtection)"
$out += "TamperProtectionSource=$((Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender\Features' -Name TamperProtectionSource -EA SilentlyContinue).TamperProtectionSource)"
$out += "DisableAntiSpyware=$((Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender' -Name DisableAntiSpyware -EA SilentlyContinue).DisableAntiSpyware)"
$out += "DisableAntiVirus=$((Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender' -Name DisableAntiVirus -EA SilentlyContinue).DisableAntiVirus)"
$out += "WdBoot.Start=$((Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Services\WdBoot' -Name Start -EA SilentlyContinue).Start)"
$out += "WdFilter.Start=$((Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Services\WdFilter' -Name Start -EA SilentlyContinue).Start)"
$out += "WinDefend.Start=$((Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Services\WinDefend' -Name Start -EA SilentlyContinue).Start)"
$out += "--- services ---"
foreach ($s in 'WinDefend','WdNisSvc','WdFilter','WdBoot','MDCoreSvc') {
  $out += "SVC ${s}: $((Get-Service $s -EA SilentlyContinue).Status)"
}
$out += "--- Mp status ---"
try {
  $st = Get-MpComputerStatus -ErrorAction Stop
  $out += "AMServiceEnabled=$($st.AMServiceEnabled) AntivirusEnabled=$($st.AntivirusEnabled) RTP=$($st.RealTimeProtectionEnabled) SigVer=[$($st.AntivirusSignatureVersion)] SigAge=$($st.AntivirusSignatureAge) TamperProtected=$($st.IsTamperProtected)"
} catch { $out += "Get-MpComputerStatus ERROR: $($_.Exception.Message)" }
$out += "CHECK COMPLETE"
$out | Set-Content -LiteralPath $log -Encoding UTF8