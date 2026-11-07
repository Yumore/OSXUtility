Set-StrictMode -Version Latest

$script:NativeBridgeDismPath = Join-Path $env:SystemRoot 'System32\Dism.exe'

function Get-AppxPackage {
    [CmdletBinding()]
    param(
        [string]$Name = '*',
        [switch]$AllUsers,
        [string]$User
    )

    if ($User -and $User -ne [Security.Principal.WindowsIdentity]::GetCurrent().User.Value) {
        Write-Warning 'PowerShell 7 native bridge can enumerate only the current user and provisioned packages; other-user AppX inventory is not supported.'
        return
    }

    $registryPath = 'HKCU:\Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages'
    if (Test-Path -LiteralPath $registryPath) {
        foreach ($key in Get-ChildItem -LiteralPath $registryPath -ErrorAction SilentlyContinue) {
            $fullName = $key.PSChildName
            $packageName = ($fullName -split '_', 2)[0]
            if ($packageName -notlike $Name) { continue }
            $versionText = ($fullName -split '_', 3)[1]
            $version = $null
            try { $version = [version]$versionText } catch { }
            $properties = Get-ItemProperty -LiteralPath $key.PSPath -ErrorAction SilentlyContinue
            $installLocation = ''
            if ($null -ne $properties -and $null -ne $properties.PSObject.Properties['PackageRootFolder']) {
                $installLocation = [string]$properties.PackageRootFolder
            }
            [pscustomobject]@{
                Name = $packageName
                PackageFullName = $fullName
                PackageFamilyName = ($fullName -replace '_[^_]+_[^_]+_[^_]+$', '')
                Version = $version
                InstallLocation = $installLocation
                PackageUserInformation = @()
            }
        }
    }

    if ($AllUsers) {
        foreach ($package in @(Get-AppxProvisionedPackage -Online | Where-Object { $_.DisplayName -like $Name })) {
            [pscustomobject]@{
                Name = [string]$package.DisplayName
                PackageFullName = [string]$package.PackageName
                PackageFamilyName = [string]$package.DisplayName
                Version = $null
                InstallLocation = ''
                PackageUserInformation = @()
            }
        }
    }
}

function Remove-AppxPackage {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$Package,
        [switch]$AllUsers,
        [string]$User
    )

    if ($AllUsers) {
        try { Remove-AppxProvisionedPackage -Online -AllUsers -PackageName $Package }
        catch { Write-Error -Message $_.Exception.Message -ErrorAction Continue; return }
        Write-Error -Message 'The native bridge removed provisioning only; removing AppX registrations from every existing user is not supported.' -ErrorAction Continue
        return
    }
    if ($User -and $User -ne [Security.Principal.WindowsIdentity]::GetCurrent().User.Value) {
        Write-Error -Message 'Native PowerShell 7 bridge cannot remove registered AppX packages for other users.' -ErrorAction Continue
        return
    }
    $packageId = ($Package -split '_', 2)[0]
    $winget = Get-Command -Name 'winget.exe' -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($null -eq $winget) { throw "WinGet is required to remove the current-user AppX package '$packageId' through the native bridge." }
    $output = @(& $winget.Source 'uninstall' '--id' $packageId '--exact' '--disable-interactivity' '--accept-source-agreements' 2>&1)
    $exitCode = $LASTEXITCODE
    if ($exitCode -ne 0) { throw ("WinGet could not remove current-user AppX package '{0}' (exit={1}): {2}" -f $packageId, $exitCode, ($output -join ' ')) }
}

function Get-AppxProvisionedPackage {
    [CmdletBinding()]
    param([switch]$Online)

    if (-not (Test-Path -LiteralPath $script:NativeBridgeDismPath -PathType Leaf)) { throw "DISM was not found: $script:NativeBridgeDismPath" }
    $output = @(& $script:NativeBridgeDismPath '/Online' '/English' '/Get-ProvisionedAppxPackages' 2>&1)
    $exitCode = $LASTEXITCODE
    if ($exitCode -ne 0) { throw ("DISM could not enumerate provisioned AppX packages (exit={0}): {1}" -f $exitCode, ($output -join ' ')) }

    $record = @{ DisplayName = ''; PackageName = '' }
    foreach ($lineObject in $output) {
        $line = [string]$lineObject
        if ($line -match '^\s*DisplayName\s*:\s*(?<value>.+?)\s*$') { $record.DisplayName = $Matches.value; continue }
        if ($line -match '^\s*PackageName\s*:\s*(?<value>.+?)\s*$') {
            $record.PackageName = $Matches.value
            [pscustomobject]@{ DisplayName = $record.DisplayName; PackageName = $record.PackageName }
            $record = @{ DisplayName = ''; PackageName = '' }
        }
    }
}

function Remove-AppxProvisionedPackage {
    [CmdletBinding()]
    param(
        [switch]$Online,
        [switch]$AllUsers,
        [Parameter(Mandatory = $true)][string]$PackageName
    )

    $output = @(& $script:NativeBridgeDismPath '/Online' '/English' '/Remove-ProvisionedAppxPackage' ("/PackageName:{0}" -f $PackageName) 2>&1)
    $exitCode = $LASTEXITCODE
    if ($exitCode -ne 0) { throw ("DISM could not remove provisioned AppX package (exit={0}): {1}" -f $exitCode, ($output -join ' ')) }
}

function Remove-ProvisionedAppxPackage {
    [CmdletBinding()]
    param(
        [switch]$Online,
        [switch]$AllUsers,
        [Parameter(Mandatory = $true)][string]$PackageName
    )

    Remove-AppxProvisionedPackage -Online:$Online -AllUsers:$AllUsers -PackageName $PackageName
}

function Get-ComputerRestorePoint {
    [CmdletBinding()]
    param()

    Get-CimInstance -Namespace 'root/default' -ClassName 'SystemRestore' -ErrorAction Stop | ForEach-Object {
        [pscustomobject]@{
            SequenceNumber = [uint32]$_.SequenceNumber
            Description = [string]$_.Description
            CreationTime = [string]$_.CreationTime
            RestorePointType = [uint32]$_.RestorePointType
        }
    }
}

function Enable-ComputerRestore {
    [CmdletBinding()]
    param([Parameter(Mandatory = $true)][string]$Drive)

    $result = Invoke-CimMethod -Namespace 'root/default' -ClassName 'SystemRestore' -MethodName 'Enable' -Arguments @{ Drive = $Drive } -ErrorAction Stop
    if ($result.ReturnValue -ne 0) { throw "System Restore enable failed with code $($result.ReturnValue)." }
}

function Checkpoint-Computer {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$Description,
        [Parameter(Mandatory = $true)][string]$RestorePointType
    )

    $typeValue = switch ($RestorePointType) {
        'MODIFY_SETTINGS' { 12 }
        'APPLICATION_INSTALL' { 0 }
        'APPLICATION_UNINSTALL' { 1 }
        default { throw "Unsupported restore point type: $RestorePointType" }
    }
    $result = Invoke-CimMethod -Namespace 'root/default' -ClassName 'SystemRestore' -MethodName 'CreateRestorePoint' -Arguments @{ Description = $Description; RestorePointType = $typeValue; EventType = 100 } -ErrorAction Stop
    if ($result.ReturnValue -ne 0) { throw "System Restore point creation failed with code $($result.ReturnValue)." }
}

Export-ModuleMember -Function Get-AppxPackage, Remove-AppxPackage, Get-AppxProvisionedPackage, Remove-AppxProvisionedPackage, Remove-ProvisionedAppxPackage, Get-ComputerRestorePoint, Enable-ComputerRestore, Checkpoint-Computer
