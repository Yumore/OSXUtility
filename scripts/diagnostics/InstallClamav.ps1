$ErrorActionPreference = 'Continue'
$log = 'E:\Desktop\defender\build\out\_clamav-install.log'
"START $(Get-Date -Format o)" | Set-Content -LiteralPath $log
"Identity: $([Security.Principal.WindowsIdentity]::GetCurrent().Name)" | Add-Content $log
try {
  winget install --id Cisco.ClamAV -e --silent --accept-package-agreements --accept-source-agreements --disable-interactivity *>> $log 2>&1
  "WINGET_EXIT=$LASTEXITCODE" | Add-Content $log
} catch {
  "WINGET_ERROR: $($_.Exception.Message)" | Add-Content $log
}
# Refresh PATH and verify
$env:Path = [System.Environment]::GetEnvironmentVariable('Path','Machine') + ';' + [System.Environment]::GetEnvironmentVariable('Path','User')
$c = Get-Command clamscan.exe -ErrorAction SilentlyContinue
if ($c) { "CLAMSCAN_FOUND: $($c.Source)" | Add-Content $log } else { "CLAMSCAN_NOT_FOUND (check C:\Program Files\ClamAV)" | Add-Content $log }
$cv = Get-ChildItem 'C:\Program Files\ClamAV\clamscan.exe' -ErrorAction SilentlyContinue
if ($cv) { "CLAMAV_EXE: $($cv.FullName)" | Add-Content $log; & $cv.FullName --version 2>&1 | Add-Content $log }
"END $(Get-Date -Format o)" | Add-Content $log
