#requires -Version 7.0
# The local synthetic identity is 42 and the two senders are 1008 and 1007.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
if(Test-Path -LiteralPath $OutputDirectory){throw 'Use a fresh directory'}
$folder=$PSScriptRoot
& "$folder\window.ps1" -Exe $Exe -OutputDirectory $OutputDirectory -Mode Bench -Visible -Test {
    . "$folder\resident.ps1"
    . "$folder\resident-sampling.ps1"
    . "$folder\frames.ps1"
    function Test-LakeCardDatabase([ValidateSet('refuse','allow','empty','saved','changed')]$action) {
        if(!(Test-Path "$root\lake-test.json") -or $Mode -ne 'Bench' -or
            [IO.Path]::GetFullPath($database) -cne [IO.Path]::GetFullPath("$run\resident\DanmakuVoice-native-internal\danmakuvoice.sqlite3")){
            throw 'Not a private synthetic test'
        }
        python -c "import sys,pathlib,json,sqlite3
action=sys.argv[2]
mode='rw' if action in ('refuse','allow') else 'ro'
db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode='+mode,uri=True)
if action=='refuse':
    db.execute('CREATE TRIGGER refuse_voice BEFORE INSERT ON bindings BEGIN SELECT RAISE(ABORT,\'synthetic voice refusal\'); END')
elif action=='allow':
    db.execute('DROP TRIGGER refuse_voice')
else:
    record=json.loads(db.execute('SELECT json FROM settings WHERE key=?',('rules',)).fetchone()[0])
    names=record.get('viewer_readings',{})
    links=db.execute('SELECT platform,user_id,preset_id,enabled FROM bindings').fetchall()
    expected={'1008':{'from':'\u62fe\u5149 1008','to':'rin' if action=='changed' else 'ri'}}
    assert names==({} if action=='empty' else expected), names
    assert links==([] if action=='empty' else [('bilibili','1008','memory',1)]), links
db.commit()
db.close()" $database $action
        if($LASTEXITCODE){throw "SQLite card check failed for $action"}
        Write-LakeTrace 'database' $action
    }
    function Set-LakeCard {
        Invoke-LakeClick '*' Edit
        Send-LakeKey 82 20
        Send-LakeKey 73 10
        Invoke-LakeClick '映月 dots.tts' -Delay 960 -Fraction 0.85
        [void](Find-LakeNode '重试保存' Button)
        if((Get-LakeEntries|Where-Object kind -eq 'Edit').value -cne 'ri'){throw 'Missing draft after refusal'}
        Test-LakeCardDatabase empty
    }
    Connect-ResidentRoom
    $before=Send-ResidentCommand @{reset=$true;timeline=@(@(80,4,140),@(770,4,140))}
    Start-Sleep -Milliseconds 1840
    $check=Send-ResidentCommand @{dump=$true}
    Assert-ResidentCounts $before $check 8
    Save-LakeSequence peek 920 {Invoke-LakeClick '拾光 1008' -Delay 0}
    Save-LakePage viewer 460
    [void](Find-LakeNode 'UID 1008' Text)
    if(!(Get-LakeEntries|Where-Object {$_.name -like '拾光 1007 *' -and $_.kind -eq 'Button'})){throw 'Archive behind card missing'}
    Test-LakeCardDatabase refuse
    Set-LakeCard
    Save-LakePage rejected
    Invoke-LakeClick '放弃草稿'
    Save-LakePage cancelled
    if((Get-LakeEntries|Where-Object kind -eq 'Edit').value){throw 'Cancelled reading remained in the editor'}
    Test-LakeCardDatabase empty
    Set-LakeCard
    Test-LakeCardDatabase allow
    Invoke-LakeClick '重试保存' -Delay 850
    Save-LakePage saved
    Test-LakeCardDatabase saved
    Save-LakeSequence dismiss 690 {Send-LakeKey 27 0}
    Save-LakePage archive
    $entries=Get-LakeEntries
    if(!($entries|Where-Object {$_.kind -eq 'Button' -and $_.name -like '拾光 1008 *' -and $_.focus})){throw 'Origin row focus not restored'}
    $other=($entries|Where-Object {$_.kind -eq 'Button' -and $_.name -like '拾光 1007 *'}).name
    if(!$other){throw 'Missing second viewer'}
    Invoke-LakeClick $other -Delay 850
    Save-LakePage other
    [void](Find-LakeNode 'UID 1007' Text)
    if((Get-LakeEntries|Where-Object kind -eq 'Edit').value){throw 'Reading leaked to another viewer'}
    Send-LakeKey 27 580
    Send-LakeKey 33 860
    Invoke-LakeClick '设置'
    Invoke-LakeClick '观众与读法'
    Save-LakePage records 400
    Invoke-LakeClick '编辑读法: 拾光 1008 · UID 1008'
    Save-LakePage edit 550
    [void](Find-LakeNode '仅这位观众 · UID 1008' Text)
    if((Get-LakeEntries |Where-Object name -ceq '读法').value -cne 'ri'){throw 'Card and settings disagree'}
    Invoke-LakeClick '读法' Edit -Fraction 0.82
    Send-LakeKey 35 50
    Send-LakeKey 78 80
    Invoke-LakeClick '完成' -Delay 810
    Save-LakePage changed
    Test-LakeCardDatabase changed
    Invoke-LakeClick '关闭设置' -Delay 740
    Invoke-LakeClick '拾光 1008' -Delay 870
    Save-LakePage both
    if((Get-LakeEntries |Where-Object kind -ceq 'Edit').value -cne 'rin'){throw 'Card did not refresh from settings'}
    Assert-ResidentCounts $check (Send-ResidentCommand @{dump=$true}) 0
}
