#requires -Version 7.0
# Restore latency is the interval to the first finished UI draw (not scanout).
# Each message is scheduled and drained while hidden, then the next history
# projection must include it. Compare identical iteration counts.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,
      [ValidateRange(1,50)][int]$Cycles=5)
$ErrorActionPreference='Stop'
$testFolder=$PSScriptRoot
& "$testFolder\window.ps1" -Mode Bench -Exe $Exe -OutputDirectory $OutputDirectory -Visible -Test {
    . "$testFolder\resident.ps1"
    . "$testFolder\resident-sampling.ps1"
    Connect-ResidentRoom
    $count=0
    foreach($output in $false,$true){
        if($output){Set-ResidentOverlay $true}
        foreach($n in 1..$Cycles){
            Send-LakeTray 3
            $state=Get-ResidentState
            if($state.main.visible -or [bool]$state.overlay -ne $output){throw "Hide failed $count"}
            $before=Send-ResidentCommand @{reset=$true;timeline=,(@(30,1,140))}
            Start-Sleep -Milliseconds 335
            $after=Send-ResidentCommand @{dump=$true}
            Assert-ResidentCounts $before $after 1
            $count++
            Restore-ResidentLake "tray-$output-$n" tray -ExpectedHistory $count
        }
    }
    Set-ResidentOverlay $false
}
