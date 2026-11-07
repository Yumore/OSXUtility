$moduleRoot = Join-Path (Split-Path -Parent $PSScriptRoot) 'scripts\modules'
Import-Module -Name (Join-Path $moduleRoot 'Common.psm1') -Force
Import-Module -Name (Join-Path $moduleRoot 'Logging.psm1') -Force
$script:HighResourceProcessCheckModule = Import-Module -Name (Join-Path $moduleRoot 'HighResourceProcessCheck.psm1') -PassThru -Force

Describe 'High resource process directory deletion eligibility' {
    It 'returns an empty preview result and writes a valid manifest when no candidate is eligible' {
        $preview = & $script:HighResourceProcessCheckModule {
            param($toolRoot)
            Get-DefenderHighResourceCandidateGroupPreviews -Candidates @() -ToolRoot $toolRoot
        } $TestDrive
        @($preview.Groups).Count | Should Be 0
        (Test-Path -LiteralPath $preview.ManifestPath -PathType Leaf) | Should Be $true
        (Get-Content -LiteralPath $preview.ManifestPath -Raw).Trim() | Should Be '[]'
    }

    It 'requires every eligible candidate in a directory group to be selected and stopped' {
        $candidateA = [pscustomobject]@{ ProcessId = 101; CandidateEligible = $true; IdentityReadable = $true }
        $candidateB = [pscustomobject]@{ ProcessId = 202; CandidateEligible = $true; IdentityReadable = $true }
        $group = [pscustomobject]@{ Candidates = @($candidateA, $candidateB) }
        $result = & $script:HighResourceProcessCheckModule {
            param($targetGroup, $selected, $stopped)
            Test-DefenderHighResourceGroupDirectoryDeletionEligible -Group $targetGroup -SelectedCandidates $selected -StoppedProcessIds $stopped
        } $group @($candidateA) @($candidateA.ProcessId)
        $result | Should Be $false
    }

    It 'allows directory deletion only after all selected group candidates stop' {
        $candidateA = [pscustomobject]@{ ProcessId = 101; CandidateEligible = $true; IdentityReadable = $true }
        $candidateB = [pscustomobject]@{ ProcessId = 202; CandidateEligible = $true; IdentityReadable = $true }
        $group = [pscustomobject]@{ Candidates = @($candidateA, $candidateB) }
        $result = & $script:HighResourceProcessCheckModule {
            param($targetGroup, $selected, $stopped)
            Test-DefenderHighResourceGroupDirectoryDeletionEligible -Group $targetGroup -SelectedCandidates $selected -StoppedProcessIds $stopped
        } $group @($candidateA, $candidateB) @($candidateA.ProcessId, $candidateB.ProcessId)
        $result | Should Be $true
    }

    It 'rejects directory deletion when any candidate stop failed' {
        $candidateA = [pscustomobject]@{ ProcessId = 101; CandidateEligible = $true; IdentityReadable = $true }
        $candidateB = [pscustomobject]@{ ProcessId = 202; CandidateEligible = $true; IdentityReadable = $true }
        $group = [pscustomobject]@{ Candidates = @($candidateA, $candidateB) }
        $result = & $script:HighResourceProcessCheckModule {
            param($targetGroup, $selected, $stopped)
            Test-DefenderHighResourceGroupDirectoryDeletionEligible -Group $targetGroup -SelectedCandidates $selected -StoppedProcessIds $stopped
        } $group @($candidateA, $candidateB) @($candidateA.ProcessId)
        $result | Should Be $false
    }
}
