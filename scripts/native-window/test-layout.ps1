#requires -Version 7.0
# No OBS instance or browser source. Never starts a listener.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
$pass=@{Exe=$Exe;OutputDirectory=$OutputDirectory;Mode='Direct';Visible=$true}
function Get-Level([string]$label) {
    $slider=Find-LakeNode $label Slider
    $pattern=$slider.GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern)
    $v=$pattern.Current.Value
    Write-LakeTrace 'read' @{name=$label;percent=$v}
    return $v
}
& "$PSScriptRoot\window.ps1" @pass -Test {
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开'
    Invoke-LakeClick '设置'
    Invoke-LakeClick 'OBS 叠加层'
    Invoke-LakeClick '调整画面'
    Save-LakePage preview
    Invoke-LakeClick '高级'
    Save-LakePage top
    if((Get-Level '暗角') -ne 60){throw 'Unexpected starting vignette'}
    # Click between the actual circular handle end stops, using its real height.
    $rect=(Find-LakeNode '暗角' Slider).Current.BoundingRectangle
    $fraction=0.25+0.5*($rect.Height/2.5)/$rect.Width
    Invoke-LakeClick '暗角' Slider -Fraction $fraction
    if((Get-Level '暗角') -ne 25){throw 'Press/release in a single frame was lost'}
    Set-LakeFront
    Send-LakeKey 39 490
    Save-LakePage keyboard
    if((Get-Level '暗角') -ne 26 -or (Get-Level '历史清晰度') -ne 72){throw 'Keyboard step or independent sliders failed'}
    $client=[LakeWin]::Client($h)
    Send-LakeWheel -600 ($client.w-328) ($client.h-270)
    Invoke-LakeClick '右下' RadioButton -Fraction 0.13
    Save-LakePage draft
    Invoke-LakeClick '关闭设置'
    Save-LakePage review
    Invoke-LakeClick '继续编辑'
    Invoke-LakeClick '保存叠加层设置' -Delay 810
    [void](Find-LakeNode '已保存' Text)
    Send-LakeWheel -1820 ($client.w-328) ($client.h-270)
    Invoke-LakeClick '启用网页叠加层' CheckBox -Fraction 0.92
    if((Get-LakeEntries|Where-Object name -ceq '启用网页叠加层').checked -cne 'On'){throw 'Toggle did not reach the draft'}
    Invoke-LakeClick '返回设置'
    Invoke-LakeClick '放弃修改并返回'
    Save-LakePage overview
    Invoke-LakeClick 'OBS 设置'
    Invoke-LakeClick '高级'
    Invoke-LakeClick '自动启动 OBS' CheckBox -Fraction 0.9
    Invoke-LakeClick '关闭设置'
    Invoke-LakeClick '放弃更改并返回'
    [void](Find-LakeNode '调整画面' Button)
}
& "$PSScriptRoot\window.ps1" @pass -Reopen -Width 780 -Height 580 -Test {
    Set-LakeFront
    Invoke-LakeClick '设置'
    Invoke-LakeClick 'OBS 叠加层'
    Invoke-LakeClick '调整画面'
    Save-LakePage preview
    Invoke-LakeClick '高级'
    Save-LakePage top
    if((Get-Level '暗角') -ne 26 -or (Get-Level '历史清晰度') -ne 72){throw 'Reopened values do not match'}
    $client=[LakeWin]::Client($h)
    Send-LakeWheel -840 ($client.w-330) ($client.h-256)
    Save-LakePage position
    Send-LakeWheel -2040 ($client.w-330) ($client.h-256)
    Save-LakePage web
    if((Get-LakeEntries|Where-Object name -ceq '启用网页叠加层').checked -cne 'Off'){throw 'Discarded draft applied'}
    python -c "import json,sys,pathlib,sqlite3
with sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True) as c:
    d=json.loads(c.execute('select json from settings where key=?',('overlay',)).fetchone()[0])
    if (d['corner'],d['enabled'],d['vignette'],d['history_opacity'])!=('bottom_right',False,0.26,0.72): raise ValueError('overlay mismatch')
" $database
    if($LASTEXITCODE){throw 'SQLite readback failed'}
    Send-LakeKey 27 600
    [void](Find-LakeNode '调整画面' Button)
    Invoke-LakeClick 'OBS 设置'
    Invoke-LakeClick '高级'
    if((Get-LakeEntries|Where-Object name -ceq '自动启动 OBS').checked -cne 'On'){throw 'Changed connection settings on discard'}
}
