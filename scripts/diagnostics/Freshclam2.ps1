$ErrorActionPreference = 'Continue'
$log = 'E:\Desktop\defender\build\out\_freshclam.log'
"START $(Get-Date -Format o)" | Set-Content -LiteralPath $log
"Identity: $([Security.Principal.WindowsIdentity]::GetCurrent().Name)" | Add-Content $log

# Create database dir + minimal config
$dbDir = 'C:\ProgramData\ClamAV'
New-Item -ItemType Directory -Path $dbDir -Force -ErrorAction SilentlyContinue | Out-Null
$cfg = @(
  'DatabaseDirectory C:\ProgramData\ClamAV',
  'DatabaseMirror database.clamav.net',
  'LogTime yes',
  'NotifyClamd no',
  'Checks 24'
)
Set-Content -LiteralPath 'C:\Program Files\ClamAV\freshclam.conf' -Value $cfg -Encoding ASCII
"CONFIG WRITTEN" | Add-Content $log
Get-Content 'C:\Program Files\ClamAV\freshclam.conf' | Add-Content $log

# Run freshclam (download database)
& 'C:\Program Files\ClamAV\freshclam.exe' --stdout 2>&1 | ForEach-Object { $_ } | Add-Content $log
"FRESHCLAM_EXIT=$LASTEXITCODE" | Add-Content $log
"END $(Get-Date -Format o)" | Add-Content $log
