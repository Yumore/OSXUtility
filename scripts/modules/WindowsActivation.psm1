Set-StrictMode -Version Latest

$script:WindowsActivationSourceRoot = 'scripts\thirdParty\windowsActivation'
$script:WindowsActivationExpectedFiles = @{
    'upstream\Check-Activation-Status-WMI.ps1' = '7671EBF63B827C6751E758186E95C78E44F0844989E9A7FE4F1AAD9A3F965617'
    'upstream\LICENSE' = 'A77344E6DE1E79889E5539DC5468DF546641F016916834E3BBDC3907407F48B1'
    'upstream\CLIC-LICENSE' = 'D963C82B0A526CBE6F833EBD62431A71E1A3B0EF1B80167C420326780224817A'
}

function Test-AntiDefenderWindowsPlatform {
    [CmdletBinding()]
    param([Parameter(Mandatory)][PlatformID]$Platform)
    return $Platform -eq [PlatformID]::Win32NT
}

function Test-AntiDefenderWindowsHost {
    return Test-AntiDefenderWindowsPlatform -Platform ([Environment]::OSVersion.Platform)
}

function Get-AntiDefenderWindowsSystemDirectory {
    $systemDirectory = [Environment]::SystemDirectory
    if ([string]::IsNullOrWhiteSpace($systemDirectory) -or -not [IO.Path]::IsPathRooted($systemDirectory)) {
        throw 'Windows system directory could not be resolved safely.'
    }
    return [IO.Path]::GetFullPath($systemDirectory).TrimEnd('\')
}

function Resolve-AntiDefenderWindowsActivationAssets {
    [CmdletBinding()]
    param([Parameter(Mandatory)][string]$ToolRoot)

    $toolRootPath = [IO.Path]::GetFullPath($ToolRoot)
    $toolRootPathRoot = [IO.Path]::GetPathRoot($toolRootPath)
    if ($toolRootPath -ne $toolRootPathRoot) { $toolRootPath = $toolRootPath.TrimEnd('\') }
    if (-not (Test-Path -LiteralPath $toolRootPath -PathType Container)) {
        throw 'Windows activation tool root is missing.'
    }
    $ancestorPath = $toolRootPath
    while (-not [string]::IsNullOrWhiteSpace($ancestorPath)) {
        if ((Get-Item -LiteralPath $ancestorPath -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "Windows activation tool root contains a reparse point: $ancestorPath"
        }
        $parentPath = [IO.Directory]::GetParent($ancestorPath)
        if ($null -eq $parentPath -or $parentPath.FullName -eq $ancestorPath) { break }
        $ancestorPath = $parentPath.FullName
    }
    $root = [IO.Path]::GetFullPath((Join-Path $toolRootPath $script:WindowsActivationSourceRoot))
    $rootPathRoot = [IO.Path]::GetPathRoot($root)
    if ($root -ne $rootPathRoot) { $root = $root.TrimEnd('\') }
    foreach ($directoryPath in @(
        (Join-Path $toolRootPath 'scripts'),
        (Join-Path $toolRootPath 'scripts\thirdParty'),
        $root,
        (Join-Path $root 'upstream')
    )) {
        if (-not (Test-Path -LiteralPath $directoryPath -PathType Container)) {
            throw "Windows activation source directory is missing: $directoryPath"
        }
        if ((Get-Item -LiteralPath $directoryPath -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "Windows activation source directory is a reparse point: $directoryPath"
        }
    }
    $manifestPath = Join-Path $root 'SourceManifest.json'
    if (-not (Test-Path -LiteralPath $manifestPath -PathType Leaf)) {
        throw 'Windows activation source manifest is missing.'
    }
    if ((Get-Item -LiteralPath $manifestPath -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw 'Windows activation source manifest is a reparse point.'
    }
    $manifest = Get-Content -LiteralPath $manifestPath -Raw -Encoding UTF8 -ErrorAction Stop | ConvertFrom-Json -ErrorAction Stop
    if ([string]$manifest.Repository -ne 'https://github.com/gravesoft/CAS' -or
        [string]$manifest.Commit -ne '5d2f48b18af15719a289c3de860af87ce2063838' -or
        [string]$manifest.License -ne 'MIT') {
        throw 'Windows activation source manifest does not match the reviewed CAS version.'
    }

    $resolved = @{}
    foreach ($relativePath in $script:WindowsActivationExpectedFiles.Keys) {
        $fullPath = [IO.Path]::GetFullPath((Join-Path $root $relativePath))
        if (-not $fullPath.StartsWith($root + '\', [StringComparison]::OrdinalIgnoreCase)) {
            throw "Windows activation source path escapes its directory: $relativePath"
        }
        if (-not (Test-Path -LiteralPath $fullPath -PathType Leaf)) {
            throw "Windows activation source file is missing: $relativePath"
        }
        if ((Get-Item -LiteralPath $fullPath -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "Windows activation source file is a reparse point: $relativePath"
        }
        $manifestEntry = @($manifest.Files | Where-Object { [string]$_.Path -eq $relativePath.Replace('\', '/') })
        if ($manifestEntry.Count -ne 1 -or [string]$manifestEntry[0].Sha256 -ne $script:WindowsActivationExpectedFiles[$relativePath]) {
            throw "Windows activation source manifest entry is invalid: $relativePath"
        }
        $fileBytes = [IO.File]::ReadAllBytes($fullPath)
        $sha256 = [Security.Cryptography.SHA256]::Create()
        try { $actualHash = [BitConverter]::ToString($sha256.ComputeHash($fileBytes)).Replace('-', '') }
        finally { $sha256.Dispose() }
        if ($actualHash -ne $script:WindowsActivationExpectedFiles[$relativePath]) {
            throw "Windows activation source hash mismatch: $relativePath"
        }
        $resolved[$relativePath] = $fullPath
        if ($relativePath -eq 'upstream\Check-Activation-Status-WMI.ps1') {
            if (@($fileBytes | Where-Object { $_ -gt 127 }).Count -gt 0) {
                throw 'Windows activation diagnostic source must remain ASCII for Windows PowerShell stdin execution.'
            }
            $resolved.ScriptText = [Text.UTF8Encoding]::new($false, $true).GetString($fileBytes)
        }
    }
    return $resolved
}

function Invoke-AntiDefenderWindowsChildProcess {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory)][string]$FilePath,
        [Parameter(Mandatory)][string[]]$Arguments,
        [ValidateRange(1, 600)][int]$TimeoutSeconds = 60,
        [AllowNull()][string]$StandardInputText = $null
    )

    $startInfo = [Diagnostics.ProcessStartInfo]::new()
    $startInfo.FileName = $FilePath
    $startInfo.UseShellExecute = $false
    $startInfo.CreateNoWindow = $true
    $startInfo.RedirectStandardOutput = $true
    $startInfo.RedirectStandardError = $true
    $startInfo.RedirectStandardInput = $null -ne $StandardInputText
    foreach ($argument in $Arguments) { [void]$startInfo.ArgumentList.Add($argument) }

    $process = [Diagnostics.Process]::new()
    $process.StartInfo = $startInfo
    try {
        if (-not $process.Start()) { throw "Could not start process: $FilePath" }
        $stdoutTask = $process.StandardOutput.ReadToEndAsync()
        $stderrTask = $process.StandardError.ReadToEndAsync()
        if ($null -ne $StandardInputText) {
            $process.StandardInput.Write($StandardInputText)
            $process.StandardInput.Close()
        }
        if (-not $process.WaitForExit($TimeoutSeconds * 1000)) {
            try { $process.Kill($true) } catch { }
            throw "Process timed out after $TimeoutSeconds seconds: $FilePath"
        }
        $process.WaitForExit()
        return [pscustomobject]@{
            ExitCode = [int]$process.ExitCode
            Output = [string]$stdoutTask.GetAwaiter().GetResult()
            ErrorOutput = [string]$stderrTask.GetAwaiter().GetResult()
        }
    }
    finally { $process.Dispose() }
}

function Invoke-AntiDefenderCasDiagnosticProcess {
    [CmdletBinding()]
    param([Parameter(Mandatory)][string]$ScriptText)

    $powershellPath = Join-Path (Get-AntiDefenderWindowsSystemDirectory) 'WindowsPowerShell\v1.0\powershell.exe'
    if (-not (Test-Path -LiteralPath $powershellPath -PathType Leaf)) {
        throw 'Windows PowerShell executable is unavailable.'
    }
    $arguments = @('-NoProfile', '-NonInteractive', '-Command', '-')
    $encodedScript = [Convert]::ToBase64String([Text.Encoding]::ASCII.GetBytes($ScriptText))
    $commandText = "& ([ScriptBlock]::Create([Text.Encoding]::ASCII.GetString([Convert]::FromBase64String('$encodedScript')))) -Pass"
    return Invoke-AntiDefenderWindowsChildProcess -FilePath $powershellPath -Arguments $arguments -TimeoutSeconds 90 -StandardInputText $commandText
}

function Get-AntiDefenderWindowsActivationStatus {
    [CmdletBinding()]
    param([Parameter(Mandatory)][string]$ToolRoot)

    if (-not (Test-AntiDefenderWindowsHost)) {
        return [pscustomobject]@{ Success = $false; Output = ''; Error = 'Windows-only operation.'; ExitCode = $null }
    }
    try {
        $assets = Resolve-AntiDefenderWindowsActivationAssets -ToolRoot $ToolRoot
        $result = Invoke-AntiDefenderCasDiagnosticProcess -ScriptText $assets.ScriptText
        $output = [string]$result.Output
        $errorOutput = [string]$result.ErrorOutput
        if ([int]$result.ExitCode -ne 0 -and [string]::IsNullOrWhiteSpace($errorOutput)) { $errorOutput = $output }
        return [pscustomobject]@{
            Success = ([int]$result.ExitCode -eq 0)
            Output = $output
            Error = if ([int]$result.ExitCode -ne 0) { $errorOutput } else { '' }
            ExitCode = [int]$result.ExitCode
        }
    }
    catch {
        return [pscustomobject]@{ Success = $false; Output = ''; Error = $_.Exception.Message; ExitCode = $null }
    }
}

function Invoke-AntiDefenderWindowsActivationProcess {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory)][string]$CscriptPath,
        [Parameter(Mandatory)][string]$SlmgrPath
    )

    $command = New-AntiDefenderWindowsActivationCommand -SystemDirectory (Split-Path -Parent $CscriptPath)
    if ($command.CscriptPath -ne $CscriptPath -or $command.SlmgrPath -ne $SlmgrPath) {
        throw 'Activation command paths do not match the Windows system directory.'
    }
    return Invoke-AntiDefenderWindowsChildProcess -FilePath $command.CscriptPath -Arguments $command.Arguments -TimeoutSeconds 120
}

function New-AntiDefenderWindowsActivationCommand {
    [CmdletBinding()]
    param([Parameter(Mandatory)][string]$SystemDirectory)

    $cscriptPath = Join-Path $SystemDirectory 'cscript.exe'
    $slmgrPath = Join-Path $SystemDirectory 'slmgr.vbs'
    return [pscustomobject]@{
        CscriptPath = $cscriptPath
        SlmgrPath = $slmgrPath
        Arguments = @('//nologo', $slmgrPath, '/ato')
    }
}

function Invoke-AntiDefenderWindowsActivation {
    [CmdletBinding(SupportsShouldProcess = $true, ConfirmImpact = 'Low')]
    param([switch]$Confirmed)

    if (-not $Confirmed.IsPresent) {
        return [pscustomobject]@{ Success = $false; ExitCode = $null; Output = ''; Error = 'User confirmation is required before attempting activation.' }
    }
    if (-not (Test-AntiDefenderWindowsHost)) {
        return [pscustomobject]@{ Success = $false; ExitCode = $null; Output = ''; Error = 'Windows-only operation.' }
    }
    try {
        $systemDirectory = Get-AntiDefenderWindowsSystemDirectory
        $command = New-AntiDefenderWindowsActivationCommand -SystemDirectory $systemDirectory
        if (-not (Test-Path -LiteralPath $command.CscriptPath -PathType Leaf)) { throw 'Windows cscript.exe is unavailable.' }
        if (-not (Test-Path -LiteralPath $command.SlmgrPath -PathType Leaf)) { throw 'Windows slmgr.vbs is unavailable.' }
        if (-not $PSCmdlet.ShouldProcess($command.SlmgrPath, 'Attempt activation using the currently installed license (slmgr.vbs /ato)')) {
            return [pscustomobject]@{ Success = $false; ExitCode = $null; Output = ''; Error = 'Activation was not executed.' }
        }
        $result = Invoke-AntiDefenderWindowsActivationProcess -CscriptPath $command.CscriptPath -SlmgrPath $command.SlmgrPath
        $exitCode = [int]$result.ExitCode
        $errorOutput = [string]$result.ErrorOutput
        if ($exitCode -ne 0 -and [string]::IsNullOrWhiteSpace($errorOutput)) { $errorOutput = [string]$result.Output }
        return [pscustomobject]@{
            Success = ($exitCode -eq 0)
            ExitCode = $exitCode
            Output = [string]$result.Output
            Error = if ($exitCode -ne 0) { $errorOutput } else { '' }
        }
    }
    catch {
        return [pscustomobject]@{ Success = $false; ExitCode = $null; Output = ''; Error = $_.Exception.Message }
    }
}

Export-ModuleMember -Function Get-AntiDefenderWindowsActivationStatus, Invoke-AntiDefenderWindowsActivation
