$toolRoot = Split-Path -Parent $PSScriptRoot

Describe 'Legacy maintenance static hygiene' {
    It 'does not include Dism++ in active menu, build, or maintenance code' {
        $activeFiles = @(
            (Join-Path $toolRoot 'scripts\StartDefenderMaintenanceMenu.ps1'),
            (Join-Path $toolRoot 'scripts\BuildDefenderExe.ps1'),
            (Join-Path $toolRoot 'scripts\InvokeDefenderMaintenance.ps1')
        )
        foreach ($path in $activeFiles) {
            (Get-Content -LiteralPath $path -Raw -Encoding UTF8) | Should Not Match 'DismPlusRuntime|Dism\+\+|dismPlus'
        }
        $finalizer = Get-Content -LiteralPath (Join-Path $toolRoot 'scripts\release\FinalizeAntiDefenderRelease.ps1') -Raw -Encoding UTF8
        $finalizer | Should Not Match 'DismPlusRuntime|Dism\+\+'
        $finalizer | Should Match 'antidefender-release'
    }
}