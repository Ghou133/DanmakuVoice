#requires -Version 7.0
# Only the qa-resident loopback platform is used, with generated PNGs
# decoded through the application's catalog cache and memory-only audio.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,[switch]$Morning)
$ErrorActionPreference='Stop'
if(Test-Path -LiteralPath $OutputDirectory){throw 'Use a fresh directory'}
$folder=$PSScriptRoot
$size=if($Morning){@{Width=1040;Height=740}}else{@{Width=780;Height=580}}
& "$folder\window.ps1" -Exe $Exe -OutputDirectory $OutputDirectory -Mode Bench -Visible @size -Test {
    . "$folder\resident.ps1"
    . "$folder\frames.ps1"
    Connect-ResidentRoom
    if($Morning){
        Invoke-LakeClick '设置'
        Invoke-LakeClick '通用'
        Invoke-LakeClick '晨雾' RadioButton -Delay 1020
        Invoke-LakeClick 'English'
        Send-LakeKey 27 630
        Invoke-LakeClick 'Close settings' -Delay 690
    }
    function Get-ChatLabel([string]$Chinese,[string]$English){
        if($Morning){return $English}
        return $Chinese
    }
    function Test-ChatPosts([int]$Expected,[string]$ModeName){
        $ack=Send-ResidentCommand @{chat=$ModeName}
        Write-LakeTrace 'posts' @{expected=$Expected;actual=$ack.posts;state=$ModeName}
        if($ack.posts -ne $Expected -or $ack.live.history.messages){throw 'Wrong POST count or optimistic local echo'}
    }
    function Test-ChatDraft([string]$Expected){
        $entry=Get-LakeEntries|Where-Object kind -eq 'Edit'
        if(!$entry -or $entry.value -cne $Expected){throw "Draft mismatch, expected <$Expected>"}
    }
    function Test-ChatFeedback([string]$Label){
        $item=Get-LakeEntries|Where-Object {$_.kind -eq 'Text' -and $_.name.StartsWith($Label)}
        if(!$item){throw "Missing $Label"}
        $r=[LakeWin]::Client($h)
        if($item.box[1]+$item.box[3] -gt $r.h -or $item.box[0]+$item.box[2] -gt $r.w){throw "Feedback outside client $Label"}
    }
    $em=Get-ChatLabel '表情包' 'Emoticons'
    $go=Get-ChatLabel '发送' 'Send'
    $retry=Get-ChatLabel '重试' 'Retry'
    $entry=Get-LakeEntries|Where-Object kind -eq 'Edit'
    Invoke-LakeClick $entry.name Edit
    Send-LakeKey 65 80
    Send-LakeKey 66 80
    Save-LakePage typed
    Test-ChatDraft 'ab'
    $send=(Find-LakeNode $go Button).Current.BoundingRectangle
    $menu=(Find-LakeNode $em Button).Current.BoundingRectangle
    if($menu.Width -lt 60 -or $send.Width -lt 60 -or $menu.Right -gt $send.Left){throw 'Action targets too small or overlapping'}
    Save-LakeSequence open 730 {Invoke-LakeClick $em -Fraction .15 -Delay 0}
    Save-LakePage empty
    Test-ChatFeedback (Get-ChatLabel '暂无可发送的表情包' 'No available emoticons')
    Test-ChatPosts 0 slow
    Invoke-LakeClick (Get-ChatLabel '刷新' 'Refresh') -Delay 410
    Save-LakePage pending
    Test-ChatFeedback (Get-ChatLabel '正在读取表情包…' 'Loading emoticons…')
    Save-LakePage gallery 1620
    $bad=(Find-LakeNode '害羞 1' Button).Current
    if($bad.IsEnabled){throw 'Locked sticker enabled'}
    $r=[LakeWin]::Client($h)
    $box=$bad.BoundingRectangle
    Send-LakeClick ($box.X-$r.x+$box.Width/2) ($box.Y-$r.y+$box.Height/2) 'Locked sticker'
    Test-ChatPosts 0 catalog
    Invoke-LakeClick '晚安电台' TabItem
    Save-LakePage second
    [void](Find-LakeNode '开心 20' Button)
    Send-LakeKey 39 440
    Save-LakePage long
    [void](Find-LakeNode '开心 40' Button)
    Send-LakeKey 36 450
    [void](Find-LakeNode '开心 0' Button)
    Test-ChatDraft 'ab'
    $dock=(Find-LakeNode '映月' Button).Current.BoundingRectangle
    $bottom=(Find-LakeNode '眨眼 7' Button).Current.BoundingRectangle
    $last=(Find-LakeNode '害羞 11' Button).Current.BoundingRectangle
    if($bottom.Bottom -gt $last.Top -or $last.Bottom -ge $dock.Top-30){throw 'Picker covers another control'}
    Invoke-LakeClick '开心 0' -Fraction 0.78
    Save-LakePage sent 580
    Test-ChatDraft 'ab'
    Test-ChatFeedback (Get-ChatLabel '表情已发送' 'Emoticon sent')
    Test-ChatPosts 1 blocked
    Invoke-LakeClick $go -Fraction 0.82
    Save-LakePage blocked 490
    Test-ChatDraft 'ab'
    Test-ChatFeedback (Get-ChatLabel '弹幕被平台拦截' 'Blocked by the platform')
    Test-ChatPosts 2 partial
    Invoke-LakeClick $em
    Save-LakePage partial 460
    Test-ChatFeedback (Get-ChatLabel '个人表情加载失败' 'Personal pack unavailable')
    Test-ChatPosts 2 broken
    Invoke-LakeClick $retry
    Save-LakePage error 560
    Test-ChatFeedback (Get-ChatLabel '表情未刷新' 'Could not refresh')
    Test-ChatPosts 2 catalog
    Invoke-LakeClick $retry
    Save-LakePage recovered 460
    if(Get-LakeEntries|Where-Object name -ceq $retry){throw 'Error did not clear'}
    [void](Find-LakeNode '开心 0' Button)
    Test-ChatPosts 2 catalog
    Save-LakeSequence close 520 {Send-LakeKey 27 0}
    Save-LakePage closed
    Test-ChatDraft 'ab'
    if(Get-LakeEntries|Where-Object name -eq '开心 0'){throw 'Closed picker still accessible'}
    Invoke-LakeClick $go
    Save-LakePage text 520
    Test-ChatFeedback (Get-ChatLabel '已发送' 'Sent')
    Test-ChatDraft ''
    Test-ChatPosts 3 catalog
}
