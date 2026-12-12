#requires -Version 7.0
# Exercise local setup, long titles, separate default selection, per-voice
# editing and restart. No preview audio or service calls from this window.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
$pass=@{Exe=$Exe;OutputDirectory=$OutputDirectory;Mode='Direct';Visible=$true}
$long='月光落在湖面上的声音 · An unusually long preset name 0123456789'
function Measure-VoiceField([string]$Name){
    $slider=Find-LakeNode $Name Slider
    return $slider.GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern).Current.Value
}
& "$PSScriptRoot\window.ps1" @pass -Test {
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开'
    Invoke-LakeClick '设置'
    Invoke-LakeClick '声音'
    Save-LakePage start
    Invoke-LakeClick '选择声音服务'
    Save-LakePage doubao
    Invoke-LakeClick 'Fish Audio'
    Save-LakePage fish
    Invoke-LakeClick 'GPT-SoVITS'
    Save-LakePage gpt
    Invoke-LakeClick 'dots.tts'
    Save-LakePage dots
    Invoke-LakeClick '添加 dots.tts 连接' -Delay 780
    Save-LakePage local
    Invoke-LakeClick '添加 dots.tts 音色'
    Save-LakePage new
}
$prepareFixture={
    if ($Mode -ne 'Direct' -or !$Reopen -or [IO.Path]::GetFullPath($database) -ne [IO.Path]::GetFullPath("$root\app\DanmakuVoice-native-internal\danmakuvoice.sqlite3")){throw 'Unknown voice test copy'}
python -c "import pathlib,sqlite3,sys,json
with sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=rw',uri=True) as db:
    (service,),=db.execute('select id from connections where provider=?',('dots',))
    if db.execute('select count(*) from presets').fetchone()[0]: raise ValueError('nonempty voice test')
    for i,name in enumerate(('映月','月光落在湖面上的声音 · An unusually long preset name 0123456789')):
        k='voice-'+str(i)
        data=dict(id=k,name=name,connection_id=service,provider='dots',voice_id='offline-fixture-'+k,speed=1.05,volume=0.7,sovits=None)
        db.execute('insert into presets(id,name,connection_id,provider,settings_json) values(?,?,?,?,?)',(k,name,service,'dots',json.dumps(data)))
" $database
if($LASTEXITCODE){throw 'Could not seed isolated voice fixture'}
}
& "$PSScriptRoot\window.ps1" @pass -Reopen -Prepare $prepareFixture -Test {
    Set-LakeFront
    Invoke-LakeClick '设置'
    Invoke-LakeClick '声音'
    Save-LakePage start
    $choose=Find-LakeNode '设为默认' Button
    $button=Find-LakeNode $long Button
    $listen=Find-LakeNode '试听' Button 2
    # The preview target replaced the repeated initial at the leading edge.
    # Check rendered hit areas in the new order, on the actual long-name row.
    $playRect=$listen.Current.BoundingRectangle
    $editRect=$button.Current.BoundingRectangle
    $defaultRect=$choose.Current.BoundingRectangle
    $scale=[LakeWin]::GetDpiForWindow($h)/96
    if($playRect.Right -gt $editRect.Left -or $editRect.Right -gt $defaultRect.Left -or
        $playRect.Width -lt 39*$scale -or $playRect.Height -lt 43*$scale -or
        $playRect.Bottom -le $editRect.Top -or $editRect.Bottom -le $playRect.Top -or
        [Math]::Abs(($playRect.Top+$playRect.Height/2)-($defaultRect.Top+$defaultRect.Height/2)) -gt 2*$scale){throw 'Overlapping or misaligned preview, edit or default target'}
    Write-LakeTrace 'voice-targets' @{preview=$playRect.ToString();edit=$editRect.ToString();set=$defaultRect.ToString()}
    Invoke-LakeClick '设为默认' -Delay 650
    [void](Find-LakeNode $long Text)
    Save-LakePage picked
    Invoke-LakeClick '映月' -Index (@(Get-LakeEntries|Where-Object {$_.name -ceq '映月' -and $_.kind -eq 'Button'}).Count-1) -Delay 610
    Save-LakePage edit
    if((Measure-VoiceField '语速') -ne 105 -or (Measure-VoiceField '音量') -ne 70){throw 'Unexpected initial voice'}
    $rate=Find-LakeNode '语速' Slider
    $box=$rate.Current.BoundingRectangle
    $frac=(120-50)/150
    $frac=$frac+(1.-2.*$frac)*($box.Height/2.5)/$box.Width
    Invoke-LakeClick '语速' Slider -Fraction $frac -Delay 1020
    if((Measure-VoiceField '语速') -ne 120){throw 'Incorrect speed'}
    [void](Find-LakeNode '已保存' Text)
    Invoke-LakeClick '名称' Edit
    Send-LakeKey 35 60
    Send-LakeKey 65 1100
    Save-LakePage changed
    [void](Find-LakeNode '映月a' Button)
    Invoke-LakeClick '删除这个声音'
    Invoke-LakeClick '取消'
    Save-LakePage cancelled
    [void](Find-LakeNode '映月a' Button)
}
& "$PSScriptRoot\window.ps1" @pass -Reopen -Width 780 -Height 580 -Test {
    Set-LakeFront
    [void](Find-LakeNode $long Button)
    Invoke-LakeClick '设置'
    Invoke-LakeClick '声音'
    [void](Find-LakeNode $long Text)
    Save-LakePage reopened
    Invoke-LakeClick '映月a' Button
    Save-LakePage reread 610
    if((Measure-VoiceField '语速') -ne 120 -or (Measure-VoiceField '音量') -ne 70){throw 'Edits not preserved'}
    python -c "import pathlib,sqlite3,sys,json
with sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True) as db:
    d=dict((k,json.loads(v)) for k,v in db.execute('select id,settings_json from presets'))
    active=db.execute('select json_extract(json,?) from settings where key=?',('$.default_preset_id','rules')).fetchone()
    if active!=('voice-1',) or len(d)!=2: raise ValueError('default or count mismatch')
    if (d['voice-0']['name'],d['voice-0']['speed'],d['voice-1']['speed'])!=('映月a',1.2,1.05): raise ValueError('voice edits leaked or lost')
" $database
    if($LASTEXITCODE){throw 'Voice SQLite verification failed'}
}
