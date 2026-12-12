#requires -Version 7.0
# Only a Release built with --features qa-resident understands this entry.
# Pass a fresh evidence directory for every run. The default suite includes
# steady and burst input for all four real background window states.
# -Only is exploratory. The editor phase has idle chat but edits every 2.4 s.
param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [string]$Suite='Full',
    [ValidateRange(6,300)][int]$Duration=72,
    [ValidateRange(3,30)][int]$Warmup=7,
    [string]$Only
)
$ErrorActionPreference='Stop'
$full=@(
    'lake-idle-off','editor-idle-off','lake-stream-off'
    foreach($surface in 'off','on'){
        foreach($state in 'beside','covered','min','tray'){
            foreach($kind in 'idle','stream','burst'){"$state-$kind-$surface"}
        }
    }
)
$isolatedScenes=$full+@('min-sparse-off','beside-cluster-off')
# A named single scenario starts a new process and room. Only list members
# are eligible for a per-scenario pair. -Only never counts as such a run.
if($Suite -cnotin @('Pilot','Full','Short','Key','Front') -and $Suite -cnotin $isolatedScenes){throw 'Unknown suite'}
$isolated=$Suite -cin $isolatedScenes
if($isolated -and $Only){throw 'Use a suite, not a single scenario, with -Only'}
if($isolated -and $Duration -lt 60){throw 'A named isolated scenario requires at least 60 seconds'}
$testFolder=$PSScriptRoot
& "$testFolder\window.ps1" -Mode Bench -Exe $Exe -OutputDirectory $OutputDirectory -Visible -Test {
    . "$testFolder\resident.ps1"
    $residentAccessibleSetup=$true
    $abortOnTransfer=$isolated
    . "$testFolder\foreground-peer.ps1"
    . "$testFolder\resident-sampling.ps1"
    $phases=@(switch($Suite){
        'Pilot' {'min-idle-off','min-stream-off','tray-burst-off','min-idle-on','tray-stream-on','covered-burst-on','beside-stream-on','editor-idle-off','lake-stream-off'}
        'Short' {'min-stream-off','tray-burst-off','min-idle-on','tray-stream-on'}
        'Key' {'min-stream-off','tray-burst-off','min-idle-on','tray-stream-on','beside-stream-off','covered-stream-off'}
        'Front' {'lake-idle-off','editor-idle-off','lake-stream-off'}
        'Full' {$full}
        default {$Suite}
    })
    if($Only){
        $chosen=$Only -split ','
        if(@($chosen | Where-Object {$_ -notin $phases}).Count){throw "Unknown phase(s) for $Suite"}
        if(@($chosen | Sort-Object -Unique).Count -ne $chosen.Count){throw 'Duplicate phases overwrite evidence'}
        $phases=$chosen
    }
    Write-ResidentPlan 'measure-resident.ps1' @{
        suite=$Suite;only=[bool]$Only;phases=@($phases);duration=$Duration;warmup=$Warmup
    }
    $peer=[LakePeer]::new()
    try{
        Connect-ResidentRoom
        $sampler=Start-ResidentSampler (120+($Duration+$Warmup+50)*$phases.Count)
        try{
            # Settle counter discovery outside warm-up and avoid racing
            # initialization of UI Automation on the first gear click.
            $readyAt=$watch.ElapsedMilliseconds+30000
            while(!(Test-Path -LiteralPath "$run\processes.jsonl")){
                if($sampler.p.HasExited -or $watch.ElapsedMilliseconds -gt $readyAt){throw 'Sampler did not initialize'}
                Start-Sleep -Milliseconds 100
            }
            $on=$false
            $room=77
            for($idx=0;$idx -lt $phases.Count;$idx++){
                $state,$kind,$display=$phases[$idx] -split '-'
                if($idx -gt 0){
                    $room=155-$room
                    Switch-ResidentRoom $room
                }
                if(($display -eq 'on') -ne $on){
                    $on=!$on
                    Set-ResidentOverlay $on
                }
                Measure-ResidentPhase $state $kind $on $Duration $Warmup
            }
            if($on){Set-ResidentOverlay $false}
        }finally{Stop-ResidentSampler}
    }finally{$peer.Dispose()}
}
