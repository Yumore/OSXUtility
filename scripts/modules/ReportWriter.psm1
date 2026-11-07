Set-StrictMode -Version Latest

function ConvertTo-DefenderReportValue {
    [CmdletBinding()]
    param([AllowNull()][object]$Value)

    if ($null -eq $Value) {
        return $null
    }

    if ($Value -is [string]) {
        return (Get-DefenderRedactedPath -Path $Value)
    }

    if ($Value -is [System.Collections.IDictionary]) {
        $copy = [ordered]@{}
        foreach ($key in $Value.Keys) {
            $copy[$key] = ConvertTo-DefenderReportValue -Value $Value[$key]
        }
        return [pscustomobject]$copy
    }

    if ($Value -is [System.Collections.IEnumerable] -and -not ($Value -is [string])) {
        $items = @()
        foreach ($item in $Value) {
            $items += ConvertTo-DefenderReportValue -Value $item
        }
        return $items
    }

    if ($Value -is [psobject] -and -not ($Value -is [ValueType])) {
        $copy = [ordered]@{}
        foreach ($property in $Value.PSObject.Properties) {
            $copy[$property.Name] = ConvertTo-DefenderReportValue -Value $property.Value
        }
        return [pscustomobject]$copy
    }

    return $Value
}

function ConvertTo-DefenderMarkdownSummary {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][object]$RunData)

    $lines = @(
        '# Defender maintenance report',
        '',
        "- Run ID: $($RunData.RunId)",
        "- Mode: $($RunData.Mode)",
        "- Status: $($RunData.Status)",
        "- Started: $($RunData.StartedAt)",
        "- Finished: $($RunData.FinishedAt)",
        ''
    )

    foreach ($result in @($RunData.Results)) {
        $lines += "## $($result.Component)"
        $lines += ''
        $lines += "- Status: $($result.Status)"
        $lines += "- Message: $($result.Message)"
        if ($null -ne $result.Data) {
            $dataJson = $result.Data | ConvertTo-Json -Depth 8 -Compress
            $lines += ('- Data: `' + $dataJson + '`')
        }
        $lines += ''
    }

    return ($lines -join [Environment]::NewLine)
}

function Write-DefenderRunReport {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][object]$RunData
    )

    $reportsRoot = Ensure-DefenderDirectory -Path (Join-Path (Join-Path $ToolRoot 'reports') ([datetime]::Parse($RunData.StartedAt).ToString('yyyyMMdd')))
    $jsonPath = Join-Path $reportsRoot ('Run{0}{1}.json' -f $RunData.RunId, $RunData.Mode)
    $markdownPath = Join-Path $reportsRoot ('Run{0}{1}.md' -f $RunData.RunId, $RunData.Mode)
    $safeRunData = ConvertTo-DefenderReportValue -Value $RunData

    Write-DefenderLog -Component 'Report' -Message ('写入 JSON 报告：{0}' -f $jsonPath)
    $safeRunData | ConvertTo-Json -Depth 16 | Set-Content -LiteralPath $jsonPath -Encoding UTF8
    Write-DefenderLog -Component 'Report' -Message ('写入 Markdown 报告：{0}' -f $markdownPath)
    (ConvertTo-DefenderMarkdownSummary -RunData $safeRunData) | Set-Content -LiteralPath $markdownPath -Encoding UTF8

    return [pscustomobject][ordered]@{
        JsonPath     = $jsonPath
        MarkdownPath = $markdownPath
    }
}

function Write-DefenderApplicationsCsv {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$ToolRoot,
        [Parameter(Mandatory = $true)][string]$RunId,
        [Parameter(Mandatory = $true)][object[]]$Applications
    )

    $reportsRoot = Ensure-DefenderDirectory -Path (Join-Path (Join-Path $ToolRoot 'reports') $RunId.Substring(0, 8))
    $csvPath = Join-Path $reportsRoot ('Applications{0}.csv' -f $RunId)
    Write-DefenderLog -Component 'Report' -Message ('写入应用清单 CSV：{0} rows={1}' -f $csvPath, $Applications.Count)
    $safeRows = @()

    foreach ($application in $Applications) {
        $safeRows += [pscustomobject][ordered]@{
            Name           = $application.Name
            Publisher      = $application.Publisher
            Version        = $application.Version
            InstallLocation = Get-DefenderRedactedPath -Path $application.InstallLocation
            Classification = $application.Classification
            Acknowledged   = $application.Acknowledged
        }
    }

    $safeRows | Export-Csv -LiteralPath $csvPath -NoTypeInformation -Encoding UTF8
    return $csvPath
}

Export-ModuleMember -Function ConvertTo-DefenderReportValue, ConvertTo-DefenderMarkdownSummary, Write-DefenderRunReport, Write-DefenderApplicationsCsv
