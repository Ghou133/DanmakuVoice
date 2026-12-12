#requires -Version 7.0
# Three seconds can straddle a minute change on the overlay clock.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
$testFolder=$PSScriptRoot
& "$testFolder\window.ps1" -Mode Bench -Exe $Exe -OutputDirectory $OutputDirectory -Visible -Test {
    . "$testFolder\resident.ps1"
    Set-LakeFront
    Connect-ResidentRoom
    foreach($state in 'off','on'){
      if($state -eq 'on'){Set-ResidentOverlay $true}
      Send-LakeTray 3
      Start-Sleep -Milliseconds 850
      if((Get-LakeState).visible){throw 'Expected hidden lake'}
      $startIdle=Send-ResidentCommand @{reset=$true}
      Start-Sleep -Seconds 3
      $endIdle=Send-ResidentCommand @{dump=$true}
      $before=Send-ResidentCommand @{reset=$true;timeline=@(@(500,1,880),@(1900,5,140))}
      Start-Sleep -Seconds 4
      $during=Send-ResidentCommand @{dump=$true}
      Send-LakeTray 1
      Set-LakeFront
      Start-Sleep -Milliseconds 450
      $after=Send-ResidentCommand @{dump=$true}
      Save-LakePage "$state-arrival"
      $first=$null
      foreach($frame in $during.samples.child){
          if($frame[0] -ge $during.samples.input[0][2]){
              $first=($frame[0]-$during.samples.input[0][2])/1000
              break
          }
      }
      $out=[ordered]@{
          name=$state
          idlefeed=$endIdle.live.feed_wakes-$startIdle.live.feed_wakes
          idleframes=$endIdle.samples.child.Count
          registered=$before.live.overlay
          feed=$during.live.feed_wakes-$before.live.feed_wakes
          child=$during.samples.child.Count
          first=$first
          root=$during.samples.root.Count
          pcm=$during.samples.pcm.Count
          history=$during.live.history.messages
          back=$after.samples.projected_messages
      }
      $out|ConvertTo-Json -Compress
      $out|ConvertTo-Json|Set-Content "$run\$state-check.json"
      if($out.idlefeed -or $out.idleframes -gt 5 -or $out.root -or $out.pcm -ne 6 -or $out.back -ne $out.history -or ($state -eq 'on' -and (!$out.registered -or !$out.feed -or $out.child -lt 10 -or $null -eq $out.first -or $out.first -gt 150)) -or ($state -eq 'off' -and ($out.feed -or $out.child))){throw "event $state"}
      Switch-ResidentRoom (155-$during.live.room)
    }
    Set-ResidentOverlay $false
}
