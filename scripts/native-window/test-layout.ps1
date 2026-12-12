#requires -Version 7.0
# No OBS instance or browser source. Never starts a listener.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,[string]$Probe)
$ErrorActionPreference='Stop'
$pass=@{Exe=$Exe;OutputDirectory=$OutputDirectory;Mode='Direct';Visible=$true}
# For a saved empty overlay the whole design, soft shadow included, fits
# one quadrant at the tested scale. The opposite area must be fully clear.
function Measure-Canvas([string]$Name,[ValidateSet('left','right')][string]$Side) {
    $overlay=Get-LakeWindow 'DanmakuVoice · Overlay'
    Assert-LakeHandle $overlay
    $state=Get-LakeState $overlay
    if(!(Get-LakeState).foreground -or $state.foreground -or !$state.visible -or $state.iconic){
        throw "Wrong window state while checking $Name"
    }
    $folder=Join-Path $run "wgc-$Name"
    $reply=& $Probe $p.Id $overlay.ToInt64() $folder 740
    if($LASTEXITCODE){throw "Canvas capture failed at $Name. $reply"}
    $meta=@(Import-Csv "$folder\frames.csv")
    if(!$meta.Count){throw "Missing $Name pixels"}
    foreach($m in $meta) {
        if($m.width -ne 1920 -or $m.height -ne 1080 -or $m.invalidAlpha -ne 0 -or
           [int]$m.partial -lt 40000 -or [int]$m.opaque -lt 800) {
            throw "Unexpected output dimensions or alpha at $Name"
        }
    }
    $values=python -I -B -c "import json,pathlib,sys
data=pathlib.Path(sys.argv[1]).read_bytes()
assert len(data)==1920*1080*4
m=[]
for y in (0,540):
    for x in (0,960):
        b=b''.join(data[(r*1920+x)*4:(r*1920+x+960)*4] for r in range(y,y+540))
        alpha=b[3::4]
        core=alpha.translate(bytes(1 if v>=201 else 0 for v in range(256)))
        xlist=[x+i for i in range(960) if 1 in core[i::960]]
        ylist=[y+i for i in range(540) if 1 in core[960*i:960*i+960]]
        box=[min(xlist),min(ylist),max(xlist)+1,max(ylist)+1] if xlist else None
        m.append(dict(colour=sum(b), area=len(alpha)-alpha.count(0), alpha=sum(alpha), solid=alpha.count(255), box=box))
print(json.dumps(m))" "$folder\$($meta[-1].frame).bgra"
    if($LASTEXITCODE){throw 'Failed to examine overlay quadrants'}
    $areas=$values|ConvertFrom-Json
    $active=if($Side -ceq 'left'){0}else{3}
    Write-LakeTrace 'captured-location' @{page=$Name;side=$Side;window=$state;quadrants=$areas}
    foreach($i in 0..3){
        if($i -ne $active -and $areas[$i].colour -ne 0){throw "Stale ink in quadrant $i for $Name"}
    }
    return $areas[$active]
}
function Get-Level([string]$label) {
    $slider=Find-LakeNode $label Slider
    $pattern=$slider.GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern)
    $v=$pattern.Current.Value
    Write-LakeTrace 'read' @{name=$label;percent=$v}
    return $v
}
function Test-PreviewTarget {
    # Both the thumbnail and its external caption open the same editor.
    $bounds=(Find-LakeNode '调整画面' Button).Current.BoundingRectangle
    $r=[LakeWin]::Client($h)
    $dpi=[LakeWin]::GetDpiForWindow($h)/96.0
    $compact=$r.h/$dpi -le 600
    if($bounds.Width -lt 309*$dpi -or $bounds.Height -lt 120*$dpi -or
       $bounds.Right -gt $r.x+$r.w -or $bounds.Bottom -gt $r.y+$r.h -or
       $bounds.Top -le $r.y+75*$dpi) {throw 'Incomplete layout preview target'}
    Save-LakePage 'thumbnail'
    $x=$bounds.Right-$r.x-43*$dpi
    $y=if($compact){$bounds.Top-$r.y+$bounds.Height/2}else{$bounds.Bottom-$r.y-12*$dpi}
    Send-LakeClick ([int]$x) ([int]$y) '调整画面标题' 600
    [void](Find-LakeNode '暗角深浅' Slider)
    $back=(Find-LakeNode '返回设置' Button).Current.BoundingRectangle
    if($back.Width -lt 68*$dpi -or $back.Height -lt 31*$dpi){throw 'Back link too small'}
    Invoke-LakeClick '返回设置' -Fraction 0.06 -Delay 600
    [void](Find-LakeNode '打开透明窗' Button)
    Invoke-LakeClick '调整画面' -Fraction 0.045 -Delay 600
    [void](Find-LakeNode '暗角深浅' Slider)
    Invoke-LakeClick '返回设置' -Fraction 0.94 -Delay 600
    [void](Find-LakeNode '调整画面' Button)
    # Advanced & compatibility goes straight to the full form. Probe one
    # edge at each size, and keep both thumbnail hits and the Advanced
    # footer path below as distinct coverage.
    $link=(Find-LakeNode '兼容与高级' Button).Current.BoundingRectangle
    if($link.Width -lt 309*$dpi -or $link.Height -lt 50*$dpi -or
       $link.Right -gt $r.x+$r.w -or $link.Bottom -gt $r.y+$r.h -or
       $link.Top -lt $bounds.Bottom){throw 'Missing or clipped advanced route'}
    $edge=if($compact){0.95}else{0.05}
    Invoke-LakeClick '兼容与高级' -Fraction $edge -Delay 600
    [void](Find-LakeNode '大预览' Button)
    [void](Find-LakeNode '暗角' Slider)
    [void](Find-LakeNode '历史清晰度' Slider)
    Save-LakePage compatibility
    Invoke-LakeClick '返回设置' -Delay 600
    [void](Find-LakeNode '一键添加到 OBS' Button)
    [void](Find-LakeNode '打开透明窗' Button)
}
function Test-ScaleGrip {
    # Centre the project window on its monitor for a sustained capture.
    # Do not move the physical cursor or inject global desktop input.
    Assert-LakeHandle $h
    Add-Type -AssemblyName System.Windows.Forms
    $area=[Windows.Forms.Screen]::FromHandle($h).WorkingArea
    $c=[LakeWin]::Client($h)
    $left=$area.Left+[int](($area.Width-$c.w)/2)
    $top=$area.Top+[int](($area.Height-$c.h)/2)
    if(![LakeWin]::SetWindowPos($h,0,$left,$top,0,0,0x15)){throw 'Cannot place preview'}
    Start-Sleep -Milliseconds 300
    $c=[LakeWin]::Client($h)
    $scale=[LakeWin]::GetDpiForWindow($h)/96
    $slider=Find-LakeNode '叠加层缩放' Slider
    $rect=$slider.Current.BoundingRectangle
    if ($slider.Current.IsOffscreen -or [math]::Abs($rect.Width-24*$scale) -gt 1 -or
        [math]::Abs($rect.Height-24*$scale) -gt 1 -or $rect.Left -lt $c.x -or
        $rect.Top -lt $c.y -or $rect.Right -gt $c.x+$c.w -or $rect.Bottom -gt $c.y+$c.h) {
        throw "Incomplete resize handle $rect"
    }
    $before=Get-Level '叠加层缩放'
    $x=[int]($rect.Right-$c.x-3*$scale)
    $y=[int]($rect.Bottom-$c.y-3*$scale)
    $from=($y -shl 16) -bor $x
    $to=([int]($y-10*$scale) -shl 16) -bor [int]($x-26*$scale)
    Write-LakeTrace 'corner-scale' @{x=$x;y=$y;dpiScale=$scale;rect=$rect.ToString();from=$from;to=$to}
    Send-LakeMessage 0x200 0 $from
    Send-LakeMessage 0x201 1 $from
    Start-Sleep -Milliseconds 125
    Send-LakeMessage 0x200 1 $to
    Start-Sleep -Milliseconds 145
    Send-LakeMessage 0x202 0 $to
    Start-Sleep -Milliseconds 700
    $dragged=Get-Level '叠加层缩放'
    if($dragged -ge $before -or $dragged -lt 50){throw "Corner drag did not shrink the source $before -> $dragged"}
    Invoke-LakeClick '叠加层缩放' Slider
    Send-LakeKey 39 700
    $nudged=Get-Level '叠加层缩放'
    if($nudged -ne $dragged+5){throw "Right key did not increase scale by 5 points $dragged -> $nudged"}
    Save-LakePage resized
    if($Probe) {
        $smaller=Measure-Canvas resized right
        # Resizing moves the corner offset to keep the opposite anchor.
        # Its soft shadow can extend beyond the canvas by a different amount.
        # Measure both axes of the unclipped high-alpha text and spine.
        $a=$unscaled.box
        $b=$smaller.box
        $observed=($b[2]-$b[0])/($a[2]-$a[0])
        $heightRatio=($b[3]-$b[1])/($a[3]-$a[1])
        $expected=$nudged/$before
        Write-LakeTrace 'captured-scale' @{actual=$observed;vertical=$heightRatio;expected=$expected}
        if($smaller.area -ge $unscaled.area -or [math]::Abs($observed-$expected) -gt 0.015 -or
            [math]::Abs($heightRatio-$expected) -gt 0.015 -or $b[2] -ge $a[2] -or $b[3] -ge $a[3]) {
            throw "Output scale $observed x $heightRatio differs from saved scale $expected"
        }
    }
    python -I -B -c "import json,sys,pathlib,sqlite3
with sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True) as c:
    d=json.loads(c.execute('select json from settings where key=?',('overlay',)).fetchone()[0])
    if d['corner']!='bottom_right' or d['enabled'] or round(d['scale']*100)!=int(sys.argv[2]): raise ValueError('placement mismatch')
" $database $nudged
    if($LASTEXITCODE){throw 'Grip change was not saved to SQLite'}
}
function Show-OverlayWebSwitch {
    # On a long drawer Windows may deliver a wheel notch to the nested preview
    # or its parent. Require a real, fully visible checkbox before clicking it.
    $r=[LakeWin]::Client($h)
    $dpi=[LakeWin]::GetDpiForWindow($h)/96
    for($scroll=0;$scroll -le 5;$scroll++){
        $node=Find-LakeNode '启用网页叠加层' CheckBox
        $rect=$node.Current.BoundingRectangle
        $top=$rect.Top-$r.y
        $bottom=$rect.Bottom-$r.y
        Write-LakeTrace 'web-switch-visibility' @{top=$top;bottom=$bottom;scrolls=$scroll;off=$node.Current.IsOffscreen}
        if(!$node.Current.IsOffscreen -and $top -ge (170*$dpi) -and $bottom -le $r.h-28*$dpi){return}
        if($scroll -eq 5){break}
        $delta=if($top -lt 170*$dpi){480}else{-840}
        Send-LakeWheel $delta ($r.w-286*$dpi) ($r.h-138*$dpi) 540
    }
    throw 'Could not bring the entire web source switch into view using the wheel'
}
& "$PSScriptRoot\window.ps1" @pass -Test {
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开'
    Invoke-LakeClick '设置'
    Invoke-LakeClick 'OBS 叠加层'
    Test-PreviewTarget
    if($Probe) {
        Invoke-LakeClick '打开透明窗' -Delay 750
        $initialCanvas=Measure-Canvas initial left
    }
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
    if($Probe) {
        $draftCanvas=Measure-Canvas unsaved left
        # The slider is explicitly auto-saved. The corner selected in the
        # advanced form is still a draft until Save, even on the same page.
        if($draftCanvas.alpha -ge 0.8*$initialCanvas.alpha){throw 'Saved shadow did not reach the live output'}
        python -I -B -c "import json,sys,pathlib,sqlite3
with sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True) as c:
    d=json.loads(c.execute('select json from settings where key=?',('overlay',)).fetchone()[0])
    if (d['corner'],d['enabled'],d['vignette'],d['history_opacity'])!=('top_left',False,0.26,0.72): raise ValueError('draft and automatic save were conflated')
" $database
        if($LASTEXITCODE){throw 'Unexpected settings before saving corner'}
    }
    Invoke-LakeClick '关闭设置'
    Save-LakePage review
    Invoke-LakeClick '继续编辑'
    Invoke-LakeClick '保存叠加层设置' -Delay 810
    [void](Find-LakeNode '全部已保存' Text)
    if($Probe) {
        $moved=Measure-Canvas committed right
        if($moved.alpha -ge 0.8*$initialCanvas.alpha -or [math]::Abs($moved.alpha/$draftCanvas.alpha-1) -gt 0.035) {
            throw 'Saving the new position lost the auto-saved shadow'
        }
    }
    Send-LakeWheel -1820 ($client.w-328) ($client.h-270)
    Show-OverlayWebSwitch
    Save-LakePage web-before
    Invoke-LakeClick '启用网页叠加层' CheckBox -Fraction 0.92
    if((Get-LakeEntries|Where-Object name -ceq '启用网页叠加层').checked -cne 'On'){throw 'Toggle did not reach the draft'}
    Invoke-LakeClick '返回设置'
    Invoke-LakeClick '放弃修改并返回'
    Save-LakePage overview
    Invoke-LakeClick 'OBS 设置'
    Save-LakePage connection
    Invoke-LakeClick '高级'
    Save-LakePage advanced
    if(Get-LakeEntries|Where-Object name -ceq '清除已保存的 OBS 密码'){throw 'No saved password in this fresh profile'}
    Invoke-LakeClick '自动启动 OBS' CheckBox -Fraction 0.9
    Invoke-LakeClick '关闭设置'
    Save-LakePage leave
    Invoke-LakeClick '放弃更改并返回'
    [void](Find-LakeNode '调整画面' Button)
}
& "$PSScriptRoot\window.ps1" @pass -Reopen -Width 780 -Height 580 -Test {
    Set-LakeFront
    Invoke-LakeClick '设置'
    Invoke-LakeClick 'OBS 叠加层'
    Test-PreviewTarget
    Invoke-LakeClick '调整画面'
    Save-LakePage preview
    Invoke-LakeClick '高级'
    Save-LakePage top
    if((Get-Level '暗角') -ne 26 -or (Get-Level '历史清晰度') -ne 72){throw 'Reopened values do not match'}
    $client=[LakeWin]::Client($h)
    Send-LakeWheel -840 ($client.w-330) ($client.h-256)
    Save-LakePage position
    Send-LakeWheel -2040 ($client.w-330) ($client.h-256)
    Show-OverlayWebSwitch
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
    Save-LakePage narrow
    Invoke-LakeClick '高级'
    Save-LakePage more
    if((Get-LakeEntries|Where-Object name -ceq '自动启动 OBS').checked -cne 'On'){throw 'Changed connection settings on discard'}
    Invoke-LakeClick '返回设置'
    if($Probe) {
        [void](Find-LakeNode '打开透明窗' Button)
        Invoke-LakeClick '打开透明窗' -Delay 740
        $unscaled=Measure-Canvas reopened right
    }
    Invoke-LakeClick '调整画面'
    Test-ScaleGrip
}
