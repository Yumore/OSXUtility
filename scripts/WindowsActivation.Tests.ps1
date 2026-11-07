$script:WindowsActivationProjectRoot = Split-Path -Parent $PSScriptRoot
$script:WindowsActivationModulePath = Join-Path $PSScriptRoot 'modules\WindowsActivation.psm1'

function New-WindowsActivationTestModule {
    return Import-Module -Name $script:WindowsActivationModulePath -PassThru -Force -ErrorAction Stop
}

Describe 'Windows activation integration safety contracts' {
    It 'classifies only Windows NT as a supported platform' {
        $module = New-WindowsActivationTestModule
        $windows = $module.Invoke({ Test-AntiDefenderWindowsPlatform -Platform ([PlatformID]::Win32NT) })
        $linux = $module.Invoke({ Test-AntiDefenderWindowsPlatform -Platform ([PlatformID]::Unix) })
        $windows | Should Be $true
        $linux | Should Be $false
    }

    It 'resolves only source files whose pinned hashes match the manifest' {
        $module = New-WindowsActivationTestModule
        $resolved = $module.Invoke({ param($toolRoot) Resolve-AntiDefenderWindowsActivationAssets -ToolRoot $toolRoot }, $script:WindowsActivationProjectRoot)
        $resolved.Count | Should Be 4
        $resolved.ScriptText.Length | Should BeGreaterThan 0
        (Test-Path -LiteralPath $resolved['upstream\Check-Activation-Status-WMI.ps1'] -PathType Leaf) | Should Be $true
        (Test-Path -LiteralPath $resolved['upstream\LICENSE'] -PathType Leaf) | Should Be $true
        (Test-Path -LiteralPath $resolved['upstream\CLIC-LICENSE'] -PathType Leaf) | Should Be $true
    }

    It 'rejects a changed CAS script even when the files remain readable' {
        $module = New-WindowsActivationTestModule
        $testRoot = Join-Path $TestDrive 'activation-tool-root'
        $destination = Join-Path $testRoot 'scripts\thirdParty\windowsActivation'
        [IO.Directory]::CreateDirectory((Split-Path -Parent $destination)) | Out-Null
        Copy-Item -LiteralPath (Join-Path $script:WindowsActivationProjectRoot 'scripts\thirdParty\windowsActivation') -Destination $destination -Recurse
        Add-Content -LiteralPath (Join-Path $destination 'upstream\Check-Activation-Status-WMI.ps1') -Value '# changed after pinning'

        $errorMessage = $null
        try {
            $module.Invoke({ param($toolRoot) Resolve-AntiDefenderWindowsActivationAssets -ToolRoot $toolRoot }, $testRoot) | Out-Null
        }
        catch { $errorMessage = $_.Exception.Message }
        $errorMessage | Should Match 'source hash mismatch'
    }

    It 'contains no service-start or modern-license-acquisition operation in the audited CAS script' {
        $sourcePath = Join-Path $script:WindowsActivationProjectRoot 'scripts\thirdParty\windowsActivation\upstream\Check-Activation-Status-WMI.ps1'
        $source = Get-Content -LiteralPath $sourcePath -Raw
        $source -match '(?i)\bsasv\b|\bStart-Service\b|\bSet-Service\b|AcquireModernLicenseForWindows|EditionUpgradeManagerObj' | Should Be $false
    }

    It 'runs only the verified in-memory CAS bytes through PowerShell stdin' {
        $source = Get-Content -LiteralPath $script:WindowsActivationModulePath -Raw
        $source | Should Match "'-Command', '-'"
        $source | Should Match '-StandardInputText\s+\$commandText'
        $source.Contains("'-File',") | Should Be $false
        $casPath = Join-Path $script:WindowsActivationProjectRoot 'scripts\thirdParty\windowsActivation\upstream\Check-Activation-Status-WMI.ps1'
        (Get-Content -LiteralPath $casPath -Raw) -match '[^\x00-\x7F]' | Should Be $false
    }

    It 'constructs only the fixed cscript slmgr /ato command line' {
        $module = New-WindowsActivationTestModule
        $systemDirectory = 'C:\Windows\System32'
        $command = $module.Invoke({ param($directory) New-AntiDefenderWindowsActivationCommand -SystemDirectory $directory }, $systemDirectory)
        $command.CscriptPath | Should Be 'C:\Windows\System32\cscript.exe'
        $command.SlmgrPath | Should Be 'C:\Windows\System32\slmgr.vbs'
        ($command.Arguments -join '|') | Should Be '//nologo|C:\Windows\System32\slmgr.vbs|/ato'
    }

    It 'requires explicit confirmation and ShouldProcess before any activation process call' {
        $tokens = $null
        $parseErrors = $null
        $ast = [System.Management.Automation.Language.Parser]::ParseFile($script:WindowsActivationModulePath, [ref]$tokens, [ref]$parseErrors)
        $parseErrors.Count | Should Be 0
        $activationFunction = @($ast.FindAll({
            param($node)
            $node -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq 'Invoke-AntiDefenderWindowsActivation'
        }, $true) | Select-Object -First 1)[0]
        $activationFunction | Should Not Be $null
        $body = $activationFunction.Extent.Text
        $body | Should Match 'SupportsShouldProcess\s*=\s*\$true'
        $confirmationIndex = $body.IndexOf('if (-not $Confirmed.IsPresent)', [StringComparison]::Ordinal)
        $shouldProcessIndex = $body.IndexOf('$PSCmdlet.ShouldProcess', [StringComparison]::Ordinal)
        $processCallIndex = $body.IndexOf('Invoke-AntiDefenderWindowsActivationProcess -CscriptPath', [StringComparison]::Ordinal)
        ($confirmationIndex -ge 0) | Should Be $true
        ($shouldProcessIndex -gt $confirmationIndex) | Should Be $true
        ($processCallIndex -gt $shouldProcessIndex) | Should Be $true
    }
}
