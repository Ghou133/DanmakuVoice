#requires -Version 7.0
# Uninterrupted happy path, separate from test-rules.ps1 (injected DB failures).
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
if(Test-Path -LiteralPath $OutputDirectory){throw 'Use an empty test directory'}
$pass=@{Exe=$Exe;OutputDirectory=$OutputDirectory;Mode='Direct';Visible=$true}
function Assert-Gift([string]$Value){
    $items=Get-LakeEntries
    $control=@($items|Where-Object {$_.kind -ceq 'Edit' -and $_.name -ceq '礼物最低金额（元）'})
    if($control.Count -ne 1 -or $control[0].value -cne $Value -or
       @($items|Where-Object {$_.kind -ceq 'CheckBox' -and $_.name -ceq '礼物' -and $_.checked -ceq 'On'}).Count -ne 1 -or
       @($items|Where-Object {$_.kind -ceq 'CheckBox' -and $_.name -ceq '免费礼物也读' -and $_.checked -ceq 'Off'}).Count -ne 1) {
        throw "Expected paid gifts from $Value yuan and no free gifts"
    }
    Write-LakeTrace 'gift' @{amount=$Value;gift=$true;free=$false;selection=$control[0].selection}
}
function Assert-GiftDatabase {
    python -I -B -c "import json,sqlite3,sys,pathlib
db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True)
events=json.loads(db.execute('select json from settings where key=?',('rules',)).fetchone()[0])['events']
assert events['gift_on'] and not events['free_gift_on'] and events['gift_threshold_yuan']==10.0, events
db.close()" $database
    if($LASTEXITCODE){throw 'Gift rule did not persist'}
}
function Open-Gift {
    Set-LakeFront
    Invoke-LakeClick '设置'
    Save-LakePage settings
    Invoke-LakeClick '播报规则'
    Save-LakePage rules
    if(Get-LakeEntries|Where-Object name -ceq '礼物最低金额（元）'){throw 'Unexpected expanded advanced options'}
    Invoke-LakeClick '播报哪些消息'
}
& "$PSScriptRoot\window.ps1" @pass -Test {
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开'
    Save-LakePage lake
    Open-Gift
    Assert-Gift '5'
    Save-LakePage before
    Invoke-LakeClick '礼物最低金额（元）' Edit -Fraction 0.78
    $field=Get-LakeEntries|Where-Object name -ceq '礼物最低金额（元）'
    if(!$field.focus -or $field.selection -notcontains '5'){throw 'First click must select the original text'}
    Assert-Gift '5'
    Send-LakeKey 49
    Send-LakeKey 48
    Assert-Gift '10'
    if(!(Get-LakeState).foreground){throw 'Window lost focus during entry'}
    Start-Sleep -Milliseconds 950
    if(!(Get-LakeState).foreground){throw 'Window lost focus while awaiting autosave'}
    Assert-GiftDatabase
    [void](Find-LakeNode '撤销' Button)
    Save-LakePage saved
    Invoke-LakeClick '关闭设置'
    [void](Find-LakeNode '选择声音' Button)
    Save-LakePage returned
}
& "$PSScriptRoot\window.ps1" @pass -Reopen -Test {
    Assert-GiftDatabase
    Open-Gift
    Assert-Gift '10'
    Save-LakePage readback
}
