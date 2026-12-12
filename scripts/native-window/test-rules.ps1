#requires -Version 7.0
# Direct entry, fresh portable copy. Requires Python 3 with sqlite3.
# The failure trigger is installed only in this copy's new empty database.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
& "$PSScriptRoot\window.ps1" -Exe $Exe -OutputDirectory $OutputDirectory -Mode Direct -Visible -Test {
Set-LakeFront
Invoke-LakeClick '进入湖面，下次直接打开'
Invoke-LakeClick '设置'
Save-LakePage settings
Invoke-LakeClick '播报规则'
Save-LakePage rules
if(Get-LakeEntries |Where-Object name -eq '礼物最低金额（元）'){throw 'Gift settings visible on first visit'}
Invoke-LakeClick '播报哪些消息'
Save-LakePage filters
function Assert-LakeGroup([string]$expected){
    $node=Get-LakeEntries |Where-Object {$_.name -eq '合并连续赠送的礼物' -and $_.kind -eq 'CheckBox'}
    if($node.checked -cne $expected){throw "Gift grouping expected $expected"}
}
function Get-LakeGiftText {
    (Get-LakeEntries |Where-Object { $_.name -eq '礼物' -and $_.kind -eq 'Edit'}).value
}
function Assert-LakeGiftAmount([string]$expect) {
    $node=Get-LakeEntries | Where-Object name -ceq '礼物最低金额（元）'
    if($node.value -cne $expect){throw "Gift amount should be $expect. Actual $($node.value)"}
}
function Set-LakeGiftTen {
    # Auto-save deliberately waits for a focused editor. Check ownership
    # before typing and again at the commit deadline, without a second edit.
    Set-LakeFront
    Invoke-LakeClick '礼物最低金额（元）' Edit -Fraction 0.78
    Send-LakeKey 49
    Send-LakeKey 48
    Assert-LakeGiftAmount '10'
    if(!(Get-LakeState).foreground){ throw 'Focus interrupted before the rule commit deadline' }
    Start-Sleep -Milliseconds 860
    if(!(Get-LakeState).foreground){ throw 'Focus interrupted during the rule commit deadline' }
}
Assert-LakeGiftAmount '5'
function Set-LakeRulesFailure([bool]$block) {
    if(!(Test-Path -LiteralPath "$root\lake-test.json") -or
       [IO.Path]::GetFullPath($database) -ne [IO.Path]::GetFullPath("$root\app\DanmakuVoice-native-internal\danmakuvoice.sqlite3")){throw 'Unknown profile for write test'}
    python -c "import sys,sqlite3,pathlib
db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=rw',uri=True)
db.execute('CREATE TRIGGER test_rule_failure BEFORE INSERT ON settings WHEN NEW.key=\'rules\' BEGIN SELECT RAISE(ABORT,\'synthetic write refusal\'); END' if sys.argv[2]=='True' else 'DROP TRIGGER test_rule_failure')
db.commit()
db.close()" $database $block
    if($LASTEXITCODE){throw 'Failed to set test trigger'}
}
$defaults=Get-LakeEntries
if(($defaults|Where-Object name -eq '礼物').checked -cne 'On' -or ($defaults|Where-Object name -eq '免费礼物也读').checked -cne 'Off'){throw 'Unexpected default filters'}
Set-LakeRulesFailure $true
Set-LakeGiftTen
Save-LakePage rejected
Assert-LakeGiftAmount '10'
Invoke-LakeClick '返回设置'
Invoke-LakeClick '播报规则'
Save-LakePage rejectedreturn
Assert-LakeGiftAmount '10'
Invoke-LakeClick '取消'
Save-LakePage rejectedcancel
Assert-LakeGiftAmount '5'
Set-LakeGiftTen
Set-LakeRulesFailure $false
Invoke-LakeClick '重试保存'
Save-LakePage retried
Assert-LakeGiftAmount '10'
Save-LakePage saved
Invoke-LakeClick '撤销'
Save-LakePage undo
Assert-LakeGiftAmount '5'
Set-LakeGiftTen
Invoke-LakeClick '恢复默认播报规则'
Save-LakePage reset
Invoke-LakeClick '恢复默认播报规则' -Index 1
Save-LakePage resetdone
Assert-LakeGiftAmount '5'
Invoke-LakeClick '撤销'
Save-LakePage undoreset
Assert-LakeGiftAmount '10'
Invoke-LakeClick '播报模板'
Save-LakePage templates
$template = (Get-LakeEntries | Where-Object { $_.name -like '*赠送了*' -and $_.kind -eq 'Button'} |Select-Object -First 1).name
if(!$template){throw 'Missing rendered gift template'}
Invoke-LakeClick $template
Save-LakePage editing
$beforeText=Get-LakeGiftText
if(!$beforeText){throw 'No original template'}
Send-LakeKey 35
Send-LakeKey 49
Save-LakePage edited
Invoke-LakeClick '保存文案'
Save-LakePage textreceipt
if((Get-LakeGiftText) -cne ($beforeText+'1')){throw 'Template save failed'}
Invoke-LakeClick '撤销'
Save-LakePage textundo
if((Get-LakeGiftText) -cne $beforeText){throw 'Template undo failed'}
Invoke-LakeClick '播报模板'
Invoke-LakeClick '礼物连送'
Save-LakePage group
Assert-LakeGroup 'Off'
Invoke-LakeClick '合并连续赠送的礼物' CheckBox
Save-LakePage merged
Assert-LakeGroup 'On'
Invoke-LakeClick '撤销'
Save-LakePage mergedundo
Assert-LakeGroup 'Off'
Invoke-LakeClick '关闭设置'
}
& "$PSScriptRoot\window.ps1" -Exe $Exe -OutputDirectory $OutputDirectory -Mode Direct -Visible -Reopen -Test {
Set-LakeFront
Invoke-LakeClick '设置'
Invoke-LakeClick '播报规则'
Save-LakePage first
if(Get-LakeEntries |Where-Object name -eq '礼物最低金额（元）'){throw 'Optional thresholds shown without a click'}
Invoke-LakeClick '播报哪些消息'
Save-LakePage reopened
if((Get-LakeEntries |Where-Object name -eq '礼物最低金额（元）').value -ne '10'){throw 'Lost saved value'}
Invoke-LakeClick '播报哪些消息'
Invoke-LakeClick '返回设置'
Invoke-LakeClick '播报规则'
Save-LakePage collapsed
if(Get-LakeEntries |Where-Object name -eq '礼物最低金额（元）'){throw 'User collapse ignored'}
Invoke-LakeClick '关闭设置'
Save-LakePage lake
}
