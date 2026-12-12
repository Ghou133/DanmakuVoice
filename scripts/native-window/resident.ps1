# These commands are local to a single --qa-resident process started by window.ps1.
if($Mode -ne 'Bench' -or !$si.RedirectStandardInput){throw 'Expected a resident test build and an isolated profile'}
$commandSequence=[ref]0

# A ready file is published by rename. A Windows sharing lock can briefly
# outlive that rename. Only retry reading the same ID, within the original
# deadline. Never resend a command or retry a parsing / validation failure.
function Read-ResidentReply([string]$File,[int]$Id,[Diagnostics.Stopwatch]$Timeout){
    $attempt=0
    while($true){
        if($p.HasExited -or $Timeout.ElapsedMilliseconds -gt 6500){
            throw "No readable response for resident command $Id"
        }
        if([IO.File]::Exists($File)){
            try{return [IO.File]::ReadAllText($File)}
            catch [IO.IOException] {
                $code=$_.Exception.GetBaseException().HResult -band 65535
                if($code -notin 32,33){throw}
                if(++$attempt -eq 1){
                    Write-LakeTrace 'reply-sharing' @{id=$Id;code=$code;waitMs=$Timeout.ElapsedMilliseconds}
                }
            }
        }
        Start-Sleep -Milliseconds 10
    }
}

function Send-ResidentCommand([hashtable]$Fields=@{}){
    Assert-LakeHandle
    $commandSequence.Value+=1
    $id=$commandSequence.Value
    $request=(@{id=$id}+$Fields) | ConvertTo-Json -Compress -Depth 8
    $p.StandardInput.WriteLine($request)
    $p.StandardInput.Flush()
    $file=Join-Path $profileRoot "$id.json"
    $timeout=[Diagnostics.Stopwatch]::StartNew()
    $ack=Read-ResidentReply $file $id $timeout | ConvertFrom-Json -Depth 20
    if($ack.id -ne $id -or $ack.error){throw "Resident command $id failed $($ack.error)"}
    if($ack.live.web -or $ack.live.device){throw 'Unexpected device or web server'}
    return $ack
}

# Only the performance harness opts into UI Automation for preparation.
# Keep the normal window tests on their measured pointer hit targets.
$residentAccessibleSetup=$false
function Invoke-ResidentControl([string]$Name,[ValidateSet('Edit','Button')][string]$Kind='Button',
    [int]$Delay=430,[double]$Fraction=0.5){
    if(!$residentAccessibleSetup){
        Invoke-LakeClick $Name $Kind -Delay $Delay -Fraction $Fraction
        return
    }
    $element=Find-LakeNode $Name $Kind
    $node=$element.Current
    $b=$node.BoundingRectangle
    $r=[LakeWin]::Client($h)
    Assert-LakeHandle
    if($node.ProcessId -ne $p.Id -or !$node.IsEnabled -or $node.IsOffscreen -or
       $b.Width -le 0 -or $b.Height -le 0 -or $b.Left -lt $r.x -or $b.Top -lt $r.y -or
       $b.Right -gt $r.x+$r.w -or $b.Bottom -gt $r.y+$r.h -or [LakeWin]::GetForegroundWindow() -ne $h) {
        throw "Benchmark setup requires a visible, focused project window and enabled $Name"
    }
    $patterns=@($element.GetSupportedPatterns() | ForEach-Object ProgrammaticName)
    Write-LakeTrace 'uia-setup' @{label=$Name;kind=$Kind;patterns=$patterns;rect=@(($b.X-$r.x),($b.Y-$r.y),$b.Width,$b.Height)}
    if($Kind -eq 'Edit'){
        $element.SetFocus()
    }elseif($patterns -contains 'InvokePatternIdentifiers.Pattern'){
        $element.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    }else{
        # A disclosure has a selected state and may not advertise Invoke.
        $element.SetFocus()
        Start-Sleep -Milliseconds 100
        if(!(Find-LakeNode $Name $Kind).Current.HasKeyboardFocus -or [LakeWin]::GetForegroundWindow() -ne $h){
            throw "Cannot focus setup button $Name"
        }
        Send-LakeKey 32 0
    }
    Start-Sleep -Milliseconds $Delay
    if($Kind -eq 'Edit' -and !(Find-LakeNode $Name $Kind).Current.HasKeyboardFocus) {
        throw "Benchmark edit did not receive focus: $Name"
    }
}

function Connect-ResidentRoom{
    Set-LakeFront
    Invoke-ResidentControl '设置'
    Invoke-ResidentControl '直播间'
    Invoke-ResidentControl '连接直播间 77' -Delay 880
    $status=Send-ResidentCommand
    if($status.live.room -ne 77 -or !$status.live.running -or $status.dials -ne 1){
        throw 'The synthetic room did not start'
    }
}

function Switch-ResidentRoom([ValidateSet(77,78)][int]$Number){
    $before=Send-ResidentCommand
    if($before.live.room -eq $Number){throw 'Expected a different room'}
    Invoke-ResidentControl '设置'
    Invoke-ResidentControl '直播间'
    Invoke-ResidentControl '换一个'
    Invoke-ResidentControl '直播间号' Edit -Fraction 0.87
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
    Invoke-ResidentControl '切换房间' -Delay 900
    $status=Send-ResidentCommand
    if($status.live.room -ne $Number -or !$status.live.running -or $status.dials -ne 1+$before.dials -or $status.old_open -or $status.live.history.session_id -eq $before.live.history.session_id -or $status.live.history.messages){
        throw "The synthetic switch to $Number did not isolate the room"
    }
    if(@(Get-LakeNodes | Where-Object {$_.Current.Name -ceq '关闭设置'}).Count){Invoke-ResidentControl '关闭设置'}
}

function Set-ResidentOverlay([bool]$Enable){
    Invoke-ResidentControl '设置'
    Invoke-ResidentControl 'OBS 叠加层'
    $action=if($Enable){'打开透明窗'}else{'关闭透明窗'}
    Invoke-ResidentControl $action -Delay 750
    Invoke-ResidentControl '关闭设置'
    $status=Send-ResidentCommand
    $overlay=Get-LakeWindow 'DanmakuVoice · Overlay'
    if(($overlay -ne 0) -ne $Enable -or $status.live.overlay -ne $Enable -or !(Get-LakeState).foreground){throw 'Capture window state or focus mismatch'}
}
