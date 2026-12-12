#requires -Version 7.0
# Real visible hits in disposable, plain portable launches. SQLite is read-only.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
if(Test-Path -LiteralPath $OutputDirectory){throw 'Use a fresh portable copy'}
$pass=@{Exe=$Exe;OutputDirectory=$OutputDirectory;Mode='Direct';Visible=$true}
$cases=@(
    @('弹幕','danmaku','*说:*'),
    @('礼物','gift','*赠送了*'),
    @('醒目留言','super_chat','*发送了一条醒目留言*'),
    @('大航海','guard','*感谢*'),
    @('观众进场','entry','*进入了直播间*')
)
$original=@{}
$expected=@{}
function Show-TemplateControl([string]$Match){
    $r=[LakeWin]::Client($h)
    $scale=[LakeWin]::GetDpiForWindow($h)/96
    for($i=0;$i -lt 7;$i++){
        $entries=@(Get-LakeEntries|Where-Object {$_.kind -eq 'Button' -and $_.name -like $Match})
        if($entries.Count -ne 1){throw "Expected a single matching control for $Match"}
        $node=$entries[0]
        $x,$y,$width,$height=$node.box
        if(!$node.off -and $x -ge 0 -and $x+$width -le $r.w -and $y -ge 125*$scale -and $y+$height -le $r.h-32*$scale){
            if(!$node.enabled -or $height -lt 28*$scale){throw "Invalid action $Match"}
            return $node.name
        }
        $delta=if($y -lt 125*$scale){360}else{-360}
        Send-LakeWheel $delta ($r.w-180*$scale) ($r.h-130*$scale) 480
    }
    throw "Could not fully expose $Match with the wheel"
}
function Read-Template([string]$Label){
    $field=@(Get-LakeEntries|Where-Object {$_.name -ceq $Label -and $_.kind -eq 'Edit'})
    if($field.Count -ne 1 -or [string]::IsNullOrWhiteSpace($field[0].value)){throw "No text for $Label"}
    $field[0].value
}
function Assert-TemplateDatabase([string]$Stage){
    $values=python -I -B -c "import sqlite3,pathlib,sys,json
db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True)
print(json.dumps(json.loads(db.execute('select json from settings where key=?',('rules',)).fetchone()[0])['templates'],ensure_ascii=True))
db.close()" $database
    if($LASTEXITCODE){throw 'Cannot read rules in disposable database'}
    $actual=$values|ConvertFrom-Json -AsHashtable
    if($actual.Count -ne 5){throw 'Incomplete template set'}
    foreach($key in $expected.Keys){
        if($actual[$key] -cne $expected[$key]){throw "Unexpected $key at $Stage"}
    }
    Write-LakeTrace 'templates' @{stage=$Stage;values=$actual}
}
& "$PSScriptRoot\window.ps1" @pass -Test {
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开'
    Invoke-LakeClick '设置'
    Invoke-LakeClick '播报规则'
    Invoke-LakeClick '播报模板'
    Save-LakePage templates
    for($i=0;$i -lt $cases.Count;$i++){
        $label,$key,$matchText=$cases[$i]
        $name=Show-TemplateControl $matchText
        $edge=if($i%2){0.05}else{0.95}
        Invoke-LakeClick $name -Fraction $edge
        $before=Read-Template $label
        $original[$key]=$before
        $expected[$key]=$before
        Save-LakePage "edit-$key"
        foreach($step in 'undo','keep'){
            Set-LakeFront
            $field=Find-LakeNode $label Edit
            if(!$field.Current.HasKeyboardFocus){Invoke-LakeClick $label Edit -Fraction 0.81}
            if(!(Find-LakeNode $label Edit).Current.HasKeyboardFocus){throw "Lost focus on $label"}
            # The source form can wrap before its last token.
            Send-LakeKey 40 60
            Send-LakeKey 35 60
            Send-LakeKey (49+$i)
            if((Read-Template $label) -cne ($before+[string]($i+1))){throw "Draft mismatch for $key"}
            Invoke-LakeClick (Show-TemplateControl '保存文案') -Delay 570
            $expected[$key]=$before+[string]($i+1)
            if((Read-Template $label) -cne $expected[$key]){throw "Save mismatch for $key"}
            Assert-TemplateDatabase "saved-$step-$key"
            if($step -eq 'undo'){
                Invoke-LakeClick '撤销' -Delay 570
                $expected[$key]=$before
                if((Read-Template $label) -cne $before){throw "Undo mismatch for $key"}
                Assert-TemplateDatabase "undo-$key"
            }
        }
        Save-LakePage "saved-$key"
    }
    Invoke-LakeClick '关闭设置'
}
& "$PSScriptRoot\window.ps1" @pass -Reopen -Width 780 -Height 580 -Test {
    Assert-TemplateDatabase 'reopen'
    Set-LakeFront
    Invoke-LakeClick '设置'
    Invoke-LakeClick '播报规则'
    Invoke-LakeClick '播报模板'
    Save-LakePage reopened
    foreach($item in $cases){
        $label,$key,$matchText=$item
        Invoke-LakeClick (Show-TemplateControl $matchText)
        if((Read-Template $label) -cne $expected[$key]){throw "Reopen mismatch for $key"}
        if($key -eq 'gift'){
            Invoke-LakeClick (Show-TemplateControl '恢复这句') -Delay 560
            $expected[$key]=$original[$key]
            Assert-TemplateDatabase 'reset-gift-only'
            Save-LakePage reset-gift
            Invoke-LakeClick '撤销' -Delay 530
            $expected[$key]=$original[$key]+'2'
            Assert-TemplateDatabase 'undo-reset'
        }
    }
    Invoke-LakeClick '关闭设置'
    [void](Find-LakeNode '选择声音' Button)
}
