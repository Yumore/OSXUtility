Set-StrictMode -Version Latest

function Get-DefenderCombinedScanDecision {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)]
        [ValidateSet('UpdateThenScan', 'LocalScan')]
        [string]$UpdatePolicy,

        [Parameter(Mandatory = $true)]
        [bool]$LocalScanReady,

        [AllowEmptyCollection()]
        [object[]]$UpdateResults = @()
    )

    if (-not $LocalScanReady) {
        return [pscustomobject][ordered]@{
            Decision = 'Failure'
            Status = 'Failure'
            Message = 'ClamAV 本地扫描器或病毒库不可用，无法继续联合查杀。'
            FailedUpdates = @($UpdateResults | Where-Object { $_.Status -in @('Partial', 'Failure') })
        }
    }

    if ($UpdatePolicy -eq 'LocalScan') {
        return [pscustomobject][ordered]@{
            Decision = 'LocalScan'
            Status = 'Success'
            Message = '按用户选择跳过在线更新，使用本地引擎和病毒库查杀。'
            FailedUpdates = @()
        }
    }

    $failedUpdates = @($UpdateResults | Where-Object { $_.Status -in @('Partial', 'Failure') })
    if ($failedUpdates.Count -gt 0) {
        return [pscustomobject][ordered]@{
            Decision = 'FallbackScan'
            Status = 'Partial'
            Message = '引擎或病毒库更新未全部完成，已验证本地 ClamAV 可用，将使用本地引擎和病毒库继续查杀。'
            FailedUpdates = $failedUpdates
        }
    }

    return [pscustomobject][ordered]@{
        Decision = 'UpdatedScan'
        Status = 'Success'
        Message = '引擎和病毒库已更新，将使用当前版本继续查杀。'
        FailedUpdates = @()
    }
}

Export-ModuleMember -Function Get-DefenderCombinedScanDecision
