$ErrorActionPreference = 'Continue'
$log = 'E:\Desktop\defender\build\out\_reenable-result.txt'
$out = @()
$out += "START: $(Get-Date -Format o)"
$id = [Security.Principal.WindowsIdentity]::GetCurrent()
$pr = New-Object Security.Principal.WindowsPrincipal($id)
$out += "Identity: $($id.Name)"
$out += "IsAdmin: $($pr.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator))"

# 1. Remove DisableRealtimeMonitoring group policy
$policyPath = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows Defender\Real-Time Protection'
try {
    $val = Get-ItemProperty -Path $policyPath -Name DisableRealtimeMonitoring -ErrorAction Stop
    $out += "POLICY_BEFORE: DisableRealtimeMonitoring=$($val.DisableRealtimeMonitoring)"
    Remove-ItemProperty -Path $policyPath -Name DisableRealtimeMonitoring -ErrorAction Stop
    $out += "POLICY_REMOVED: OK"
} catch {
    $out += "POLICY_REMOVE: absent-or-error: $($_.Exception.Message)"
}

# 2. Start services
foreach ($svc in 'WinDefend','WdNisSvc') {
    try {
        $s = Get-Service -Name $svc -ErrorAction Stop
        $out += "SVC_BEFORE ${svc}: Status=$($s.Status) StartType=$($s.StartType)"
        if ($s.Status -ne 'Running') {
            Start-Service -Name $svc -ErrorAction Stop
            Start-Sleep -Seconds 3
        }
        $s2 = Get-Service -Name $svc
        $out += "SVC_AFTER ${svc}: Status=$($s2.Status)"
    } catch {
        $out += "SVC $svc ERROR: $($_.Exception.Message)"
    }
}

# 3. Update signatures
try {
    $mp = 'C:\ProgramData\Microsoft\Windows Defender\Platform'
    $latest = Get-ChildItem $mp -Directory | Sort-Object Name -Descending | Select-Object -First 1
    $mpcmd = Join-Path $latest.FullName 'MpCmdRun.exe'
    $out += "MPCMDRUN: $mpcmd"
    $sig = & $mpcmd -SignatureUpdate 2>&1
    $out += "SIGUPDATE: $sig"
    $out += "SIGUPDATE_EXIT: $LASTEXITCODE"
} catch {
    $out += "SIGUPDATE ERROR: $($_.Exception.Message)"
}

# 4. Verify status
try {
    $st = Get-MpComputerStatus
    $out += "VERIFY: AMServiceEnabled=$($st.AMServiceEnabled) AntivirusEnabled=$($st.AntivirusEnabled) RTP=$($st.RealTimeProtectionEnabled) SigVer=$($st.AntivirusSignatureVersion) SigAge=$($st.AntivirusSignatureAge)"
} catch {
    $out += "VERIFY ERROR: $($_.Exception.Message)"
}

$out += "END: $(Get-Date -Format o)"
$out | Set-Content -LiteralPath $log -Encoding UTF8
