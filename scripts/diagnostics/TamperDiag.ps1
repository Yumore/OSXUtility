$ErrorActionPreference = 'Continue'
$log = 'E:\Desktop\defender\build\out\_tamper-diag.txt'
$out = @()
$out += "START: $(Get-Date -Format o)"

# Tamper protection state
try {
  $st = Get-MpComputerStatus -ErrorAction Stop
  $out += "IsTamperProtected: $($st.IsTamperProtected)"
  $out += "AMServiceEnabled: $($st.AMServiceEnabled)"
} catch {
  $out += "Get-MpComputerStatus ERROR: $($_.Exception.Message)"
}

# ACL of the key
$out += "--- ACL HKLM\SOFTWARE\Microsoft\Windows Defender ---"
try {
  $acl = Get-Acl 'HKLM:\SOFTWARE\Microsoft\Windows Defender'
  $out += "Owner: $($acl.Owner)"
  $acl.Access | ForEach-Object {
    $out += "  $($_.IdentityReference) :: $($_.RegistryRights) :: $($_.AccessControlType)"
  }
} catch {
  $out += "Get-Acl ERROR: $($_.Exception.Message)"
}

# Exact error when writing
$out += "--- Attempt Set-ItemProperty (test value) ---"
try {
  Set-ItemProperty -Path 'HKLM:\SOFTWARE\Microsoft\Windows Defender' -Name '__dshtest' -Value 1 -ErrorAction Stop
  $out += "WRITE_TEST: OK"
  Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Microsoft\Windows Defender' -Name '__dshtest' -ErrorAction SilentlyContinue
} catch {
  $out += "WRITE_TEST ERROR: $($_.Exception.GetType().FullName): $($_.Exception.Message)"
}

# Exact error when deleting DisableAntiSpyware
$out += "--- Attempt Remove DisableAntiSpyware ---"
try {
  Remove-ItemProperty -Path 'HKLM:\SOFTWARE\Microsoft\Windows Defender' -Name 'DisableAntiSpyware' -ErrorAction Stop
  $out += "REMOVE_DisableAntiSpyware: OK"
} catch {
  $out += "REMOVE_DisableAntiSpyware ERROR: $($_.Exception.GetType().FullName): $($_.Exception.Message)"
}

$out += "END: $(Get-Date -Format o)"
$out | Set-Content -LiteralPath $log -Encoding UTF8
