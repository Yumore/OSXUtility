Set-StrictMode -Version Latest

function Test-DefenderManagementCommandIsWrite {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Command)

    return $Command -in @('CollectDiagnostics', 'RestoreQuarantine', 'RemoveDefinitions', 'EnableAntivirus')
}

function New-DefenderManagementArguments {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)]
        [ValidateSet('CheckExclusion', 'ValidateMapsConnection', 'TrustCheck', 'ListDynamicSignatures', 'ListCustomAsr', 'DisplayEcsConnection', 'ListQuarantine', 'Osca', 'CollectDiagnostics', 'RestoreQuarantine', 'RemoveDefinitions', 'EnableAntivirus')]
        [string]$Command,

        [string]$TargetPath,
        [string]$ThreatName,
        [switch]$RestoreAll,
        [string]$RestoreLocation,
        [ValidateSet('All', 'DynamicSignatures', 'Engine')][string]$DefinitionAction,
        [switch]$DlpTrace,
        [string]$SupportLogLocation
    )

    switch ($Command) {
        'CheckExclusion' {
            if ([string]::IsNullOrWhiteSpace($TargetPath)) {
                throw '-TargetPath is required for CheckExclusion.'
            }
            return @('-CheckExclusion', '-Path', (Resolve-DefenderPath -Path $TargetPath))
        }
        'ValidateMapsConnection' {
            return @('-ValidateMapsConnection')
        }
        'TrustCheck' {
            if ([string]::IsNullOrWhiteSpace($TargetPath)) {
                throw '-TargetPath is required for TrustCheck.'
            }
            return @('-TrustCheck', '-File', (Resolve-DefenderPath -Path $TargetPath -RequireExisting))
        }
        'ListDynamicSignatures' {
            return @('-ListAllDynamicSignatures')
        }
        'ListCustomAsr' {
            return @('-ListCustomASR')
        }
        'DisplayEcsConnection' {
            return @('-DisplayECSConnection')
        }
        'ListQuarantine' {
            return @('-Restore', '-ListAll')
        }
        'Osca' {
            return @('-OSCA')
        }
        'CollectDiagnostics' {
            $arguments = @('-GetFiles')
            if ($DlpTrace) {
                $arguments += @('-DlpTrace')
            }
            if (-not [string]::IsNullOrWhiteSpace($SupportLogLocation)) {
                $arguments += @('-SupportLogLocation', (Resolve-DefenderPath -Path $SupportLogLocation))
            }
            return $arguments
        }
        'RestoreQuarantine' {
            if ([string]::IsNullOrWhiteSpace($ThreatName) -and [string]::IsNullOrWhiteSpace($TargetPath)) {
                throw 'RestoreQuarantine requires -ThreatName or -TargetPath (the quarantined file path).'
            }
            if (-not [string]::IsNullOrWhiteSpace($ThreatName) -and -not [string]::IsNullOrWhiteSpace($TargetPath)) {
                throw 'RestoreQuarantine accepts either -ThreatName or -TargetPath, not both.'
            }
            $arguments = @('-Restore')
            if (-not [string]::IsNullOrWhiteSpace($ThreatName)) {
                $arguments += @('-Name', $ThreatName)
                if ($RestoreAll) {
                    $arguments += @('-All')
                }
            }
            else {
                $arguments += @('-FilePath', $TargetPath)
            }
            if (-not [string]::IsNullOrWhiteSpace($RestoreLocation)) {
                $arguments += @('-Path', (Resolve-DefenderPath -Path $RestoreLocation))
            }
            return $arguments
        }
        'RemoveDefinitions' {
            $arguments = @('-RemoveDefinitions')
            if (-not [string]::IsNullOrWhiteSpace($DefinitionAction)) {
                $arguments += @('-' + $DefinitionAction)
            }
            return $arguments
        }
        'EnableAntivirus' {
            return @('-WdEnable')
        }
    }
}

function Invoke-DefenderManagementCommand {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)]
        [ValidateSet('CheckExclusion', 'ValidateMapsConnection', 'TrustCheck', 'ListDynamicSignatures', 'ListCustomAsr', 'DisplayEcsConnection', 'ListQuarantine', 'Osca', 'CollectDiagnostics', 'RestoreQuarantine', 'RemoveDefinitions', 'EnableAntivirus')]
        [string]$Command,

        [string]$TargetPath,
        [string]$ThreatName,
        [switch]$RestoreAll,
        [string]$RestoreLocation,
        [ValidateSet('All', 'DynamicSignatures', 'Engine')][string]$DefinitionAction,
        [switch]$DlpTrace,
        [string]$SupportLogLocation,
        [switch]$Apply
    )

    if ((Test-DefenderManagementCommandIsWrite -Command $Command) -and -not $Apply) {
        return New-DefenderResult -Component 'DefenderManage' -Status 'Failure' -Message "The '$Command' command modifies Defender state and requires -Apply with the confirmation phrase." -Data $null
    }

    $mpCmdRunPath = Get-DefenderMpCmdRunPath
    if ([string]::IsNullOrWhiteSpace($mpCmdRunPath)) {
        return New-DefenderResult -Component 'DefenderManage' -Status 'Failure' -Message 'MpCmdRun.exe could not be located.' -Data $null
    }

    try {
        $arguments = New-DefenderManagementArguments -Command $Command -TargetPath $TargetPath -ThreatName $ThreatName -RestoreAll:$RestoreAll -RestoreLocation $RestoreLocation -DefinitionAction $DefinitionAction -DlpTrace:$DlpTrace -SupportLogLocation $SupportLogLocation
    }
    catch {
        return New-DefenderResult -Component 'DefenderManage' -Status 'Failure' -Message $_.Exception.Message -Data $null
    }

    $execution = Invoke-DefenderCommand -ExecutablePath $mpCmdRunPath -Arguments $arguments -Operation ('Defender management: {0}' -f $Command)
    $status = if ($execution.ExitCode -eq 0) { 'Success' } else { 'Failure' }
    $message = if ($status -eq 'Success') { "Defender command '$Command' completed successfully." } else { "Defender command '$Command' returned exit code $($execution.ExitCode)." }

    return New-DefenderResult -Component 'DefenderManage' -Status $status -Message $message -Data ([pscustomobject][ordered]@{
        Command      = $Command
        TargetPath   = $TargetPath
        ThreatName   = $ThreatName
        RestoreAll   = [bool]$RestoreAll
        MpCmdRunPath = Get-DefenderRedactedPath -Path $mpCmdRunPath
        ExitCode     = $execution.ExitCode
        Output       = $execution.Output
    })
}

Export-ModuleMember -Function Test-DefenderManagementCommandIsWrite, New-DefenderManagementArguments, Invoke-DefenderManagementCommand
