#requires -Version 7.0
# Empty profile and public controls. Exercise a dirty editor far below the fold.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
& "$PSScriptRoot\window.ps1" -Exe $Exe -OutputDirectory $OutputDirectory -Mode Direct -Visible -Width 780 -Height 580 -Test {
    $r=[LakeWin]::Client($h)
    $scale=[LakeWin]::GetDpiForWindow($h)/96
    function Move-RuleList([int]$Delta) {
        Send-LakeWheel $Delta ($r.w-172*$scale) ($r.h-96*$scale) 530
    }
    function Test-InSheet($Node){
        !$Node.off -and $Node.box[1] -ge 110*$scale -and
            $Node.box[1]+$Node.box[3] -le $r.h-30*$scale
    }
    function Assert-Jump([bool]$Want){
        $links=@(Get-LakeEntries|Where-Object {$_.kind -eq 'Button' -and $_.name -ceq '返回草稿'})
        if($links.Count -ne [int]$Want -or ($Want -and (!$links[0].enabled -or $links[0].off))){
            throw "Review draft visibility should be $Want"
        }
    }
    function Get-Entry {
        $rows=@(Get-LakeEntries|Where-Object {$_.kind -eq 'Edit' -and $_.name -ceq '观众进场'})
        if($rows.Count -ne 1 -or !(Test-InSheet $rows[0])){throw 'Entry editor not fully in view'}
        $rows[0].value
    }
    function Assert-EntryFocus {
        if(!(Get-LakeState).foreground -or !(Find-LakeNode '观众进场' Edit).Current.HasKeyboardFocus){
            throw 'Review draft must focus the actual text field in the visible foreground window'
        }
    }
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开'
    Invoke-LakeClick '设置'
    Invoke-LakeClick '播报规则'
    Invoke-LakeClick '播报模板'
    for($i=0;$i -lt 7;$i++){
        $row=@(Get-LakeEntries|Where-Object {$_.kind -eq 'Button' -and $_.name -like '*进入了直播间*'})
        if($row.Count -eq 1 -and (Test-InSheet $row[0])){break}
        Move-RuleList -360
    }
    if($row.Count -ne 1 -or !(Test-InSheet $row[0])){throw 'Could not scroll to entry template'}
    Invoke-LakeClick $row[0].name -Fraction 0.09
    Move-RuleList -360
    $before=Get-Entry
    $editor=Find-LakeNode '观众进场' Edit
    if(!$editor.Current.HasKeyboardFocus){Invoke-LakeClick '观众进场' Edit}
    if(!$before.StartsWith('{user_name}')){throw 'Unexpected entry template on a fresh profile'}
    Send-LakeKey 36 75
    Send-LakeKey 39 75
    Send-LakeKey 88 90
    Start-Sleep -Milliseconds 490
    Save-LakePage edited
    if((Get-Entry) -cne $before.Insert(1,'x')){throw 'Unexpected draft contents'}
    if((Find-LakeNode '保存文案' Button).Current.IsEnabled){throw 'Invalid template accepted'}
    $note=@(Get-LakeEntries | Where-Object {$_.name -ceq '请用插入按钮替换 {xuser_name}。' -and $_.kind -eq 'Text'})
    if($note.Count -ne 1 -or !(Test-InSheet $note[0])){throw 'The new correction must be visible beside the invalid editor'}
    Assert-Jump $false
    for($i=0;$i -lt 6;$i++){
        $top=@(Get-LakeEntries|Where-Object {$_.name -ceq '播报哪些消息' -and $_.kind -eq 'Button'})
        if($top.Count -eq 1 -and (Test-InSheet $top[0])){break}
        Move-RuleList 720
    }
    if($top.Count -ne 1 -or !(Test-InSheet $top[0])){throw 'Messages heading must be completely visible'}
    Save-LakePage above
    Assert-Jump $true
    Invoke-LakeClick '播报哪些消息' -Delay 690
    Save-LakePage away
    $other=@(Get-LakeEntries|Where-Object {$_.name -ceq '礼物最低金额（元）' -and $_.kind -eq 'Edit'})
    if($other.Count -ne 1 -or !(Test-InSheet $other[0]) -or $other[0].value -cne '5'){throw 'Filter page did not open'}
    if(Get-LakeEntries|Where-Object {$_.name -ceq '观众进场' -and $_.kind -eq 'Edit'}){throw 'Template still mounted'}
    Assert-Jump $true
    Invoke-LakeClick '返回草稿' -Fraction 0.92 -Delay 900
    Save-LakePage revealed
    Assert-EntryFocus
    if((Get-Entry) -cne $before.Insert(1,'x')){throw 'Returning to the draft changed its content'}
    Assert-Jump $false
    # The caret was immediately after the inserted x. Backspace must neither
    # overwrite a selection nor remove the last character of the template.
    Send-LakeKey 8 240
    if((Get-Entry) -cne $before){throw 'The caret was not restored to the inserted character'}
    Send-LakeKey 88 380
    if((Get-Entry) -cne $before.Insert(1,'x')){throw 'The focused draft cannot take direct input'}
    Save-LakePage continued
    Move-RuleList 1800
    Assert-Jump $true
    Invoke-LakeClick '返回草稿' -Fraction 0.07 -Delay 860
    Save-LakePage revealed-again
    if((Get-Entry) -cne $before.Insert(1,'x')){throw 'Same-section return lost the draft'}
    Assert-Jump $false
    Assert-EntryFocus
    Send-LakeKey 27 520
    Save-LakePage discarded
    if((Get-Entry) -cne $before){throw 'Escape did not discard only the invalid edit'}
    Assert-Jump $false
}
