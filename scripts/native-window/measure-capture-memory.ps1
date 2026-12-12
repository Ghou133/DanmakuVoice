#requires -Version 7
# Isolate the cost of closing and reopening an idle capture surface.
param([Parameter(Mandatory)][string]$Exe,
      [Parameter(Mandatory)][string]$OutputDirectory,
      [ValidateRange(2,30)][int]$Cycles=8,
      [switch]$SettingsOnly)
$ErrorActionPreference='Stop'
$testFolder=$PSScriptRoot
& "$testFolder\window.ps1" -Mode Bench -Exe $Exe -OutputDirectory $OutputDirectory -Visible -Test {
    . "$testFolder\resident.ps1"
    . "$testFolder\foreground-peer.ps1"
    . "$testFolder\resident-sampling.ps1"
    $residentAccessibleSetup=$true
    $peer=$null
    $sampler=$null
    Write-ResidentPlan 'measure-capture-memory.ps1' @{cycles=$Cycles;settingsOnly=[bool]$SettingsOnly}
    function Save-Footprint([string]$At,[bool]$Enabled,[int]$Seconds=6){
        Set-ResidentPhase $At
        Start-Sleep -Seconds $Seconds
        $st=Get-ResidentState
        Set-ResidentPhase between
        $sample=Send-ResidentCommand @{video_report=$true}
        if(!$sample.video.adapters){throw "Missing DXGI readings. $($sample.video.error)"}
        if(!$st.main.foreground -or !$st.main.visible -or $st.main.iconic -or [bool]$st.overlay -ne $Enabled -or
            $sample.live.overlay -ne $Enabled -or $sample.live.history.messages -or $sample.pending -or $sample.playing -or $sampler.p.HasExited){
            throw "Unexpected state at $At"
        }
        if($Enabled -and (!$st.overlay.visible -or $st.overlay.iconic -or $st.overlay.foreground -or
             $st.overlay.client[2] -ne 1920 -or $st.overlay.client[3] -ne 1080)){
            throw "Unexpected output at $At"
        }
        $p.Refresh()
        $stats=[ordered]@{phase=$At;video=$sample.video;pid=$p.Id;state=$st;handles=$p.HandleCount;threads=$p.Threads.Count;commit=$p.PrivateMemorySize64}
        Write-LakeTrace 'memory' $stats
        $At
    }
    try{
        Connect-ResidentRoom
        $sampler=Start-ResidentSampler ($Cycles*30+120)
        $until=$watch.ElapsedMilliseconds+35000
        while(!(Test-Path -LiteralPath "$run\processes.jsonl")){
            if($sampler.p.HasExited -or $watch.ElapsedMilliseconds -gt $until){throw 'Sampler startup'}
            Start-Sleep -Milliseconds 120
        }
        if(!$SettingsOnly){
            Invoke-ResidentControl '设置'
            Invoke-ResidentControl 'OBS 叠加层'
        }
        Save-Footprint 'initial' $false
        foreach($i in 1..$Cycles){
            if($SettingsOnly){
                Invoke-ResidentControl '设置'
                Invoke-ResidentControl 'OBS 叠加层'
            }else{
                Invoke-ResidentControl '打开透明窗' -Delay 850
                $capture=Get-LakeWindow 'DanmakuVoice · Overlay'
                Assert-LakeHandle $capture
            }
            Save-Footprint "on$i" (!$SettingsOnly)
            if($SettingsOnly){Invoke-ResidentControl '关闭设置'}
            else{
                Invoke-ResidentControl '关闭透明窗' -Delay 850
                if([LakeWin]::Owner($capture) -eq $p.Id){throw "Capture HWND was not destroyed"}
            }
            Save-Footprint "off$i" $false
        }
        if(!$SettingsOnly){Invoke-ResidentControl '关闭设置'}
        Save-Footprint 'rest' $false 12
    }finally{if($sampler){Stop-ResidentSampler}}
}
