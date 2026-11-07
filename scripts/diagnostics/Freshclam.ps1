$ErrorActionPreference = 'Continue'
$log = 'E:\Desktop\defender\build\out\_freshclam.log'
"START $(Get-Date -Format o)" | Set-Content -LiteralPath $log
"Identity: $([Security.Principal.WindowsIdentity]::GetCurrent().Name)" | Add-Content $log
& 'C:\Program Files\ClamAV\freshclam.exe' --stdout 2>&1 | ForEach-Object { $_ } | Add-Content $log
"FRESHCLAM_EXIT=$LASTEXITCODE" | Add-Content $log
"END $(Get-Date -Format o)" | Add-Content $log
