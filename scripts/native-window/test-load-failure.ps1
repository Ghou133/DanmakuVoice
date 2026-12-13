#requires -Version 7.0
# Only the test runner's disposable, portable SQLite copy is touched.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
$opts=@{Mode='Direct';Exe=$Exe;OutputDirectory=$OutputDirectory;Visible=$true;Width=780;Height=580}
& "$PSScriptRoot\window.ps1" @opts -Test {
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开'
    Invoke-LakeClick '设置'
    Invoke-LakeClick '播报规则'
    Invoke-LakeClick '播报哪些消息'
    Invoke-LakeClick '免费礼物也读' CheckBox -Delay 800
    if((Find-LakeNode '免费礼物也读' CheckBox).Current.IsOffscreen){throw 'Missing entered rule'}
    Save-LakePage before
}
function Set-TestRulesState([ValidateSet('invalid','verify','recover','after')][string]$State){
    if(!$Reopen -or $Mode -cne 'Direct' -or $database -cne "$root\app\DanmakuVoice-native-internal\danmakuvoice.sqlite3"){throw 'Not the expected disposable profile'}
    python -I -B -c "import sqlite3,pathlib,sys,json
mode=sys.argv[2]
path=pathlib.Path(sys.argv[1])
with sqlite3.connect(path.as_uri()+'?mode=rw',uri=True) as db:
    rules=db.execute('select json from settings where key=?',('rules',)).fetchone()[0]
    bad=json.dumps({'marker':'fixture-value-must-not-appear'})
    if mode=='invalid':
        assert json.loads(rules)['events']['free_gift_on']
        db.execute('create table qa_original_rule(data text)')
        db.execute('insert into qa_original_rule values (?)',(rules,))
        db.execute('update settings set json=? where key=?',(bad,'rules'))
    else:
        original=db.execute('select data from qa_original_rule').fetchone()[0]
        if mode=='after':
            assert json.loads(rules)==json.loads(original)
        else:
            assert rules==bad
            if mode=='recover':
                db.execute('update settings set json=? where key=?',(original,'rules'))
" $database $State
    if($LASTEXITCODE){throw "Fixture verification failed at $State"}
    if($State -ne 'invalid'){ Write-LakeTrace 'rules-fixture' $State }
}
function Assert-ReadFailure([switch]$AfterRetry) {
    [void](Find-LakeNode '无法打开档案' Text)
    # The second failure keeps the code and now confirms the retry in the same label.
    $expected = if($AfterRetry){'已重试 1 次，仍未成功  ·  DV-S03'}else{'DV-S03'}
    [void](Find-LakeNode $expected Text)
    [void](Find-LakeNode '重新读取' Button)
    $bad=Get-LakeEntries|Where-Object { $_.name -match 'fixture-value-must-not-appear|missing field|正在读取档案|播报规则' }
    if($bad){throw 'Exposed invalid setting, mixed successful state, or spinner left after failure'}
    Set-TestRulesState verify
}
& "$PSScriptRoot\window.ps1" @opts -Reopen -Prepare {Set-TestRulesState invalid} -Test {
    Set-LakeFront
    Assert-ReadFailure
    Save-LakePage failed
    Invoke-LakeClick '重新读取' -Delay 900
    Assert-ReadFailure -AfterRetry
    Save-LakePage failed-again
    Set-TestRulesState recover
    Invoke-LakeClick '重新读取' -Delay 950
    Save-LakePage ready
    Invoke-LakeClick '播报规则'
    Invoke-LakeClick '播报哪些消息'
    Save-LakePage recovered
    if((Get-LakeEntries|Where-Object name -eq '免费礼物也读').checked -cne 'On'){ throw 'Same profile was not reopened' }
    Set-TestRulesState after
}
