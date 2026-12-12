#requires -Version 7
# No args, no login or live verification. Only the new portable database can
# be made to reject the "live" setting. No system or installed profile changes.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
if(Test-Path -LiteralPath $OutputDirectory){throw 'Fresh room test directory required'}
$pass=@{Exe=$Exe;OutputDirectory=$OutputDirectory;Mode='Direct';Visible=$true}
function Test-RoomStorage([int]$number,[ValidateSet('read','block','retry')]$step='read'){
    Assert-LakeHandle
    if($Mode -ne 'Direct' -or $profileRoot -cne (Join-Path $root 'app') -or
        $database -cne (Join-Path $profileRoot 'DanmakuVoice-native-internal\danmakuvoice.sqlite3') -or
        $p.MainModule.FileName -cne $bin -or $si.ArgumentList.Count -ne 0){throw 'Unexpected window or profile'}
    python -I -B -c "import sqlite3,json,sys,pathlib
path=pathlib.Path(sys.argv[1])
assert path.resolve(strict=True)==path and not path.is_symlink()
mode='ro' if sys.argv[3]=='read' else 'rw'
db=sqlite3.connect(path.as_uri()+'?mode='+mode,uri=True)
assert json.loads(db.execute('SELECT json FROM settings WHERE key=?', ('live',)).fetchone()[0])['room_id']==int(sys.argv[2])
if sys.argv[3]=='block':
    db.execute('CREATE TRIGGER qa_live_refusal BEFORE INSERT ON settings WHEN NEW.key=\'live\' BEGIN SELECT RAISE(ABORT,\'synthetic room refusal\'); END')
elif sys.argv[3]=='retry':
    db.execute('DROP TRIGGER qa_live_refusal')
db.commit()
db.close()" $database $number $step
    if($LASTEXITCODE){throw "Unexpected room storage at $step"}
    Write-LakeTrace 'storage' @{number=$number;step=$step}
}
function Assert-RoomDraft([string]$text,[bool]$allSelected) {
    $edits=@(Get-LakeEntries | Where-Object {$_.name -ceq '直播间号' -and $_.kind -ceq 'Edit'})
    Write-LakeTrace 'room' @{controls=$edits;foreground=(Get-LakeState).foreground}
    if($edits.Count -ne 1 -or !$edits[0].focus -or $edits[0].value -cne $text -or
        (($edits[0].selection -contains $text) -ne $allSelected) -or !(Get-LakeState).foreground){
        throw "Unexpected room draft, focus or selection, expected $text selected=$allSelected"
    }
}
function Get-RoomActions {
    $save=(Find-LakeNode '保存房间号' Button).Current.BoundingRectangle
    $cancel=(Find-LakeNode '取消' Button).Current.BoundingRectangle
    if($save.Bottom -ne $cancel.Bottom -or $save.Right -ge $cancel.Left){throw 'Unaligned or overlapping room actions'}
    "$save/$cancel"
}
function Open-Room {
    Set-LakeFront
    Invoke-LakeClick '设置'
    Invoke-LakeClick '直播间'
    [void](Find-LakeNode '扫码登录' Button)
}
& "$PSScriptRoot\window.ps1" @pass -Test {
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开'
    Open-Room
    Invoke-LakeClick '填写房间号'
    Send-LakeKey 55
    Send-LakeKey 55
    Assert-RoomDraft '77' $false
    Invoke-LakeClick '保存房间号'
    Test-RoomStorage 77
    Save-LakePage original
    Invoke-LakeClick '换一个'
    Assert-RoomDraft '77' $true
    $buttons=Get-RoomActions
    Save-LakePage selected
    Invoke-LakeClick '直播间号' Edit -Fraction 0.85
    Assert-RoomDraft '77' $false
    Send-LakeKey 57
    Assert-RoomDraft '779' $false
    Send-LakeKey 27 420
    [void](Find-LakeNode '换一个' Button)
    Save-LakePage cancelled
    Test-RoomStorage 77 block
    Invoke-LakeClick '换一个'
    Assert-RoomDraft '77' $true
    Send-LakeKey 56
    Send-LakeKey 56
    Assert-RoomDraft '88' $false
    [void](Find-LakeNode '已存 77  ·  未连接' Text)
    [void](Find-LakeNode '返回也会保存' Text)
    if((Get-RoomActions) -cne $buttons){throw 'Typing moved room actions'}
    Save-LakePage typed
    Invoke-LakeClick '保存房间号' -Delay 720
    [void](Find-LakeNode '已存 77  ·  未连接' Text)
    [void](Find-LakeNode '返回时会重试' Text)
    if((Get-RoomActions) -cne $buttons){throw 'Refusal moved room actions'}
    Save-LakePage refused
    [void](Find-LakeNode '保存直播间号失败')
    Assert-RoomDraft '88' $false
    Test-RoomStorage 77 retry
    Invoke-LakeClick '保存房间号' -Delay 720
    Test-RoomStorage 88
    [void](Find-LakeNode '88' Text)
    Save-LakePage saved
    Invoke-LakeClick '关闭设置'
    Save-LakePage lake
}
& "$PSScriptRoot\window.ps1" @pass -Reopen -Test {
    Test-RoomStorage 88
    Open-Room
    [void](Find-LakeNode '88' Text)
    Save-LakePage reopened
}
