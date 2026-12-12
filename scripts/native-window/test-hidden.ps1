#requires -Version 7.0
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
$testFolder=$PSScriptRoot
& "$testFolder\window.ps1" -Mode Bench -Exe $Exe -OutputDirectory $OutputDirectory -Visible -Test {
    . "$testFolder\resident.ps1"
    Set-LakeFront
    Connect-ResidentRoom
    foreach($state in 'min','tray'){
        if($state -eq 'tray'){Send-LakeTray 3}else{[void][LakeWin]::ShowWindow($h,6)}
        Start-Sleep -Milliseconds 780
        $hidden=Get-LakeState
        $before=Send-ResidentCommand @{reset=$true;timeline=@(@(150,2,180),@(650,5,100),@(1250,1,240))}
        Start-Sleep -Milliseconds 2260
        $during=Send-ResidentCommand @{dump=$true}
        if($state -eq 'tray'){Send-LakeTray 1}else{[void][LakeWin]::ShowWindow($h,9)}
        Set-LakeFront
        Start-Sleep -Milliseconds 520
        $after=Send-ResidentCommand @{dump=$true}
        Save-LakePage "$state-back"
        $out=[ordered]@{name=$state;hidden=$hidden;before=$before.live.history.messages;during=$during.live.history.messages;pcm=$during.samples.pcm.Count;logic=$during.samples.logic;projections=$during.samples.projections;root=$during.samples.root.Count;shown=$after.samples.projected_messages;updated=$after.samples.projections;restored=(Get-LakeState)}
        $out|ConvertTo-Json -Depth 8|Set-Content "$run\$state.json"
        if($hidden.foreground -or ($state -eq 'tray' -and $hidden.visible) -or ($state -eq 'min' -and !$hidden.iconic)){throw "hide $state"}
        if($out.projections -or $out.root -or $out.pcm -ne 8 -or $out.updated -lt 1 -or $out.shown -ne 8+$out.before -or !$out.restored.foreground){throw "restore $state"}
    }
    Switch-ResidentRoom 78
}
