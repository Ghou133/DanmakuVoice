# These commands are local to a single --qa-resident process started by window.ps1.
if($Mode -ne 'Bench' -or !$si.RedirectStandardInput){throw 'Expected a resident test build and an isolated profile'}
$commandSequence=[ref]0

function Send-ResidentCommand([hashtable]$Fields=@{}){
    Assert-LakeHandle
    $commandSequence.Value+=1
    $id=$commandSequence.Value
    $request=(@{id=$id}+$Fields) | ConvertTo-Json -Compress -Depth 8
    $p.StandardInput.WriteLine($request)
    $p.StandardInput.Flush()
    $file=Join-Path $profileRoot "$id.json"
    $timeout=[Diagnostics.Stopwatch]::StartNew()
    while(![IO.File]::Exists($file)){
        if($p.HasExited -or $timeout.ElapsedMilliseconds -gt 6500){throw "No response for resident command $id"}
        Start-Sleep -Milliseconds 10
    }
    $ack=[IO.File]::ReadAllText($file) | ConvertFrom-Json -Depth 20
    if($ack.id -ne $id -or $ack.error){throw "Resident command $id failed $($ack.error)"}
    if($ack.live.web -or $ack.live.device){throw 'Unexpected device or web server'}
    return $ack
}

function Connect-ResidentRoom{
    Set-LakeFront
    Invoke-LakeClick '设置'
    Invoke-LakeClick '直播间'
    Invoke-LakeClick '连接直播间 77' -Delay 880
    $status=Send-ResidentCommand
    if($status.live.room -ne 77 -or !$status.live.running -or $status.dials -ne 1){
        throw 'The synthetic room did not start'
    }
}

function Switch-ResidentRoom([ValidateSet(77,78)][int]$Number){
    $before=Send-ResidentCommand
    if($before.live.room -eq $Number){throw 'Expected a different room'}
    Invoke-LakeClick '设置'
    Invoke-LakeClick '直播间'
    Invoke-LakeClick '换一个'
    Invoke-LakeClick '直播间号' Edit -Fraction 0.87
    function Assert-RoomDraft([string]$Step,[string]$Expected) {
        $state=Get-LakeState
        $field=@(Get-LakeEntries|Where-Object {$_.name -eq '直播间号' -and $_.kind -eq 'Edit'})
        Write-LakeTrace 'room-input' @{step=$Step; expected=$Expected; active=$state.foreground; edit=$field}
        if(!$state.foreground -or $field.Count -ne 1 -or !$field[0].focus -or $field[0].value -cne $Expected){
            $observed=Send-ResidentCommand
            Write-LakeTrace 'room-interrupted' @{room=$observed.live.room;dials=$observed.dials;running=$observed.live.running}
            throw "Room input interrupted at $Step. Expected $Expected in the focused room editor."
        }
    }
    Assert-RoomDraft 'focused' ([string]$before.live.room)
    Send-LakeKey 35 40
    Send-LakeKey 8 40
    Assert-RoomDraft 'prefix' '7'
    Send-LakeKey (48+$Number%10) 120
    Assert-RoomDraft 'target' ([string]$Number)
    Invoke-LakeClick '切换房间' -Delay 900
    $status=Send-ResidentCommand
    if($status.live.room -ne $Number -or !$status.live.running -or $status.dials -ne 1+$before.dials -or $status.old_open -or $status.live.history.session_id -eq $before.live.history.session_id -or $status.live.history.messages){
        throw "The synthetic switch to $Number did not isolate the room"
    }
    if(@(Get-LakeNodes | Where-Object {$_.Current.Name -ceq '关闭设置'}).Count){Invoke-LakeClick '关闭设置'}
}

function Set-ResidentOverlay([bool]$Enable){
    Invoke-LakeClick '设置'
    Invoke-LakeClick 'OBS 叠加层'
    $action=if($Enable){'打开透明窗'}else{'关闭透明窗'}
    Invoke-LakeClick $action -Delay 750
    Invoke-LakeClick '关闭设置'
    $status=Send-ResidentCommand
    $overlay=Get-LakeWindow 'DanmakuVoice · Overlay'
    if(($overlay -ne 0) -ne $Enable -or $status.live.overlay -ne $Enable -or !(Get-LakeState).foreground){throw 'Capture window state or focus mismatch'}
}
