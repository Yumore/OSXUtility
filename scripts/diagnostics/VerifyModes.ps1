$ErrorActionPreference = 'Continue'
$log = 'E:\Desktop\defender\build\out\_verify-modes.txt'
$exe = 'E:\Desktop\defender\release\DefenderMaintenance.exe'
$out = New-Object System.Collections.Generic.List[string]
$out.Add("START $(Get-Date -Format o)")
$adm = (New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
$out.Add("ELEVATED=$adm")
$out.Add("EXE=$exe")

function Run-Mode([string]$mode) {
    $out.Add("===== MODE=$mode =====")
    $text = & $exe -Mode $mode 2>&1 | Out-String
    $code = $LASTEXITCODE
    $out.Add($text.Trim())
    $out.Add("EXITCODE=$code")
}

Run-Mode 'UpdateDefinitions'
Run-Mode 'RegisterAutoUpdate'

$out.Add('===== TASK CHECK =====')
$t = Get-ScheduledTask -TaskName 'DefenderMaintenanceAutoUpdate' -ErrorAction SilentlyContinue
if ($t) {
    $info = $t | Get-ScheduledTaskInfo
    $out.Add("Task registered: State=$($t.State) NextRunTime=$($info.NextRunTime) LastTaskResult=$($info.LastTaskResult)")
    $out.Add("Action: [$($t.Actions[0].Execute)] [$($t.Actions[0].Arguments)]")
    $out.Add("Trigger: $($t.Triggers[0].CimClass.CimClassName)")
} else {
    $out.Add('Task NOT registered')
}

Run-Mode 'UnregisterAutoUpdate'
$t2 = Get-ScheduledTask -TaskName 'DefenderMaintenanceAutoUpdate' -ErrorAction SilentlyContinue
$out.Add("Task present after Unregister: $([bool]$t2)")

$out.Add("END $(Get-Date -Format o)")
$out | Set-Content -LiteralPath $log -Encoding UTF8
