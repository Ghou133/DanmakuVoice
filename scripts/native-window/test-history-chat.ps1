#requires -Version 7.0
# Real history, room 77, eight synthetic chat events, no physical audio.
# All outbound chat in this test goes to the qa-resident loopback fixture.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,
      [switch]$Morning,[switch]$Narrow)
$ErrorActionPreference='Stop'
if(Test-Path -LiteralPath $OutputDirectory){throw 'Use a fresh directory'}
$folder=$PSScriptRoot
$size=if($Narrow){@{Width=780;Height=580}}else{@{Width=1040;Height=740}}
& "$folder\window.ps1" -Exe $Exe -OutputDirectory $OutputDirectory -Mode Bench -Visible @size -Test {
    . "$folder\resident.ps1"
    . "$folder\resident-sampling.ps1"
    . "$folder\frames.ps1"
    Set-LakeFront
    Connect-ResidentRoom
    if($Morning){
        Invoke-LakeClick '设置'
        Invoke-LakeClick '通用'
        Invoke-LakeClick '晨雾' RadioButton -Delay 1020
        Invoke-LakeClick 'English' -Delay 610
        Send-LakeKey 27 630
        Invoke-LakeClick 'Close settings' -Delay 690
    }
    $send=if($Morning){'Send'}else{'发送'}
    $em=if($Morning){'Emoticons'}else{'表情包'}
    $link=if($Morning){'8 messages rest in the lake'}else{'8 句沉在湖里'}
    $back=if($Morning){'Back to the surface'}else{'回到水面'}
    $ratio=[LakeWin]::GetDpiForWindow($h)/96
    $client=[LakeWin]::Client($h)
    function Assert-Posts([int]$Expected,[string]$ModeName='catalog'){
        $ack=Send-ResidentCommand @{chat=$ModeName}
        Write-LakeTrace 'posts' @{expected=$Expected;actual=$ack.posts;state=$ModeName;history=$ack.live.history}
        if($ack.posts -ne $Expected -or $ack.live.history.messages -ne 8 -or
           $ack.live.history.room_id -ne 77 -or $ack.live.history.session_id -ne $check.live.history.session_id){
            throw 'Unexpected send count, optimistic echo, or room mismatch'
        }
    }
    function Assert-Composer([string]$Expected,[bool]$Deep=$true){
        if(!(Get-LakeState).foreground){throw 'Lost the foreground in the archive'}
        $list=@(Get-LakeEntries)
        $edit=@($list|Where-Object kind -eq Edit)
        $go=@($list|Where-Object {$_.kind -eq 'Button' -and $_.name -ceq $send})
        $menu=@($list|Where-Object {$_.kind -eq 'Button' -and $_.name -ceq $em})
        $up=@($list|Where-Object {$_.kind -eq 'Button' -and $_.name -ceq $back})
        if($edit.Count -ne 1 -or $edit[0].value -cne $Expected -or
           $go.Count -ne 1 -or $menu.Count -ne 1 -or $up.Count -ne [int]$Deep){
            throw 'A visible composer must follow the draft into and out of the archive'
        }
        $line=@($edit[0],$menu[0],$go[0])
        foreach($item in $line){
            $x,$y,$w,$z=$item.box
            if($item.off -or $w -lt $ratio*29 -or $x -lt 0 -or $y -lt 0 -or
               $x+$w -gt $client.w -or $y+$z -gt $client.h -or ($Deep -and $x -lt $client.w*.675)){
                throw "Clipped control $($item.name)"
            }
        }
        for($i=0;$i -lt 2;$i++){
            if(($line[$i].box[0]+$line[$i].box[2]) -gt ($line[$i+1].box[0]+0.5)){
                throw 'Composer targets overlap'
            }
        }
        if(!$edit[0].enabled -or !$menu[0].enabled -or $go[0].enabled -ne [bool]$Expected){
            throw 'Unexpected enabled state for composer'
        }
        Write-LakeTrace 'composer' @{deep=$Deep;controls=$line;main=Get-LakeState}
    }
    $before=Send-ResidentCommand @{reset=$true;timeline=@(@(80,4,140),@(770,4,140))}
    Start-Sleep -Milliseconds 1840
    $check=Send-ResidentCommand @{dump=$true}
    Assert-ResidentCounts $before $check 8
    Assert-Posts 0
    Assert-Composer '' $false
    Invoke-LakeClick '*' Edit
    Send-LakeKey 65 140
    Assert-Composer 'a' $false
    Save-LakePage surface
    Save-LakeSequence dive 1050 {Invoke-LakeClick $link -Delay 0}
    Save-LakePage archive 320
    Assert-Composer 'a'
    Invoke-LakeClick '*' Edit -Fraction 0.9
    Send-LakeKey 66 190
    Assert-Composer 'ab'
    Invoke-LakeClick $em -Fraction 0.18 -Delay 860
    [void](Find-LakeNode '开心 0' Button)
    Save-LakePage picker
    Assert-Posts 0
    Send-LakeKey 27 610
    if(Get-LakeEntries|Where-Object name -ceq '开心 0'){throw 'Esc did not dismiss the emoticon panel'}
    Assert-Composer 'ab'
    $row=@(Get-LakeEntries|Where-Object {$_.kind -eq 'Button' -and $_.name -like '拾光 1008 *'})
    if($row.Count -ne 1){throw 'No unique first row in the archive'}
    Invoke-LakeClick $row[0].name -Delay 950
    [void](Find-LakeNode 'UID 1008' Text)
    if(Get-LakeEntries|Where-Object {$_.kind -eq 'Button' -and $_.name -cin $send,$em}){
        throw 'Composer still accepts input through the viewer card'
    }
    Save-LakePage viewer
    Send-LakeKey 27 780
    Assert-Composer 'ab'
    Assert-Posts 0 blocked
    Invoke-LakeClick $send -Fraction 0.78 -Delay 770
    Assert-Composer 'ab'
    $err=if($Morning){'Blocked by the platform'}else{'弹幕被平台拦截'}
    $note=@(Get-LakeEntries|Where-Object {$_.kind -eq 'Text' -and $_.name.StartsWith($err)})
    if($note.Count -ne 1 -or $note[0].off -or $note[0].name -cne "$err  [DV-B05]" -or
       $note[0].box[0]+$note[0].box[2] -gt $client.w -or $note[0].box[1]+$note[0].box[3] -gt $client.h){
        throw 'The refusal must be visible under the draft'
    }
    Save-LakePage blocked
    Assert-Posts 1
    Save-LakeSequence rise 1050 {Invoke-LakeClick $back -Delay 0}
    Assert-Composer 'ab' $false
    Save-LakePage retained
    Invoke-LakeClick $link -Delay 1170
    Assert-Composer 'ab'
    Invoke-LakeClick $send -Fraction 0.18 -Delay 700
    Assert-Composer ''
    [void](Find-LakeNode $(if($Morning){'Sent'}else{'已发送'}) Text)
    Assert-Posts 2
    Save-LakePage sent
    Invoke-LakeClick $back -Delay 1130
    Assert-Composer '' $false
    Assert-Posts 2
    Save-LakePage returned
}
