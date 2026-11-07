$id = [Security.Principal.WindowsIdentity]::GetCurrent()
$pr = New-Object Security.Principal.WindowsPrincipal($id)
$out = 'E:\Desktop\defender\build\out\elevation-test.txt'
@(
    "Identity=$($id.Name)"
    "IsAdmin=$($pr.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator))"
    "PID=$PID"
    "Args=$(@($args) -join ' ')"
) | Set-Content -LiteralPath $out -Encoding UTF8
