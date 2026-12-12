#requires -Version 7.0
# Only opt-in qa-resident fixtures. No audience service or real identity.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,
    [int]$Width=1040,[int]$Height=740)
$ErrorActionPreference='Stop'
$folder=$PSScriptRoot
& "$folder\window.ps1" -Exe $Exe -OutputDirectory $OutputDirectory -Mode Bench -Visible -Width $Width -Height $Height -Test {
    . "$folder\resident.ps1"
    . "$folder\resident-sampling.ps1"
    $ack=Send-ResidentCommand @{rank_fixture=$true}
    if(!$ack.rank_fixture_next_room){throw 'No ranked session'}
    Connect-ResidentRoom
    Save-LakePage header
    Invoke-LakeClick '6 人在看' -Delay 760
    Save-LakePage list

    $rows=Get-LakeEntries
    if($rows | Where-Object { $_.name -match '本人|7704' -or ($_.kind -eq 'Button' -and $_.name -match '神秘|无编号') }){throw 'A private, self or missing identity is exposed'}
    foreach($disabled in @('神秘观众','无编号观众 77')){[void](Find-LakeNode $disabled Text)}
    Invoke-LakeClick '观众卡片 · 静默观众 77 · UID 7701' -Delay 920
    Save-LakePage card
    [void](Find-LakeNode 'UID 7701' Text)
    [void](Find-LakeNode '今晚还没说过话' Text)
    Invoke-LakeClick '返回观众榜' -Delay 870
    Save-LakePage back

    if(!(Find-LakeNode '观众卡片 · 静默观众 77 · UID 7701' Button).Current.HasKeyboardFocus){throw 'Did not return to the selected audience row'}
    Invoke-LakeClick '搜索用户名或 UID' Edit
    foreach($k in 55,55,48,50){Send-LakeKey $k 60}
    Save-LakePage filter
    if(Get-LakeEntries |Where-Object name -like '观众卡片*7703'){throw 'UID search returned the wrong person'}
    Invoke-LakeClick '观众卡片 · 同名观众 · UID 7702' -Delay 920
    [void](Find-LakeNode 'UID 7702' Text)
    Invoke-LakeClick '读作' Edit
    Send-LakeKey 82 50
    Send-LakeKey 73 50
    Invoke-LakeClick '映月 dots.tts' -Delay 900
    Save-LakePage saved
    if((Get-LakeEntries|Where-Object name -eq '读作').value -cne 'ri'){throw 'Missing pronunciation'}
    function Test-ViewerStore{
        python -B -c "import sys,pathlib,json,sqlite3
db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True)
rules=json.loads(db.execute('select json from settings where key=?',('rules',)).fetchone()[0])
assert rules.get('viewer_readings',{})=={'7702':{'from':'\u540c\u540d\u89c2\u4f17','to':'ri'}}
assert db.execute('select platform,user_id,preset_id,enabled from bindings').fetchall()==[('bilibili','7702','memory',1)]
db.close()" $database
        if($LASTEXITCODE){throw 'The database must contain only the selected public UID'}
    }
    Test-ViewerStore
    Send-LakeKey 27 930
    [void](Find-LakeNode '观众卡片 · 同名观众 · UID 7702')
    if((Get-LakeEntries|Where-Object name -eq '搜索用户名或 UID').value -ne '7702'){throw 'Lost the search'}
    Invoke-LakeClick '搜索用户名或 UID' Edit -Fraction 0.8
    Send-LakeKey 35 80
    Send-LakeKey 8 80
    Send-LakeKey 51 160
    Invoke-LakeClick '观众卡片 · 同名观众 · UID 7703' -Delay 920
    Save-LakePage other
    [void](Find-LakeNode 'UID 7703' Text)
    if((Get-LakeEntries|Where-Object name -eq '读作').value -eq 'ri'){throw 'Reading crossed a same-name boundary'}
    Invoke-LakeClick '返回观众榜' -Delay 980
    Invoke-LakeClick '刷新' -Delay 480
    Save-LakePage refreshed
    [void](Find-LakeNode '观众卡片 · 同名观众 · UID 7703')
    Send-LakeKey 27 610
    $end=Send-ResidentCommand @{dump=$true}
    if($end.live.history.messages -ne 0 -or $end.samples.pcm.Count -ne 0 -or $end.live.received -ne 0){throw 'Opening a ranked viewer created a synthetic message or playback'}
    Switch-ResidentRoom 78
    Invoke-LakeClick '6 人在看' -Delay 790
    Save-LakePage next
    [void](Find-LakeNode '观众卡片 · 静默观众 78 · UID 7801')
    if(Get-LakeEntries|Where-Object {$_.name -like '观众卡片*UID 77*'}){throw 'Previous room remained in the list'}
    Test-ViewerStore
    Send-LakeKey 27 550
}
