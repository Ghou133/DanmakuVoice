#requires -Version 7.4
# A real portable window, a temporary profile and the one loopback peer
# below. Check the saved address before any action that can connect.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,
      [switch]$Narrow,[string]$Probe)
$ErrorActionPreference='Stop'
. "$PSScriptRoot\scene-peer.ps1"
$scenePeer=[LakeScenePeer]::new()
$opts=@{Mode='Direct';Exe=$Exe;OutputDirectory=$OutputDirectory;Visible=$true}
if($Narrow){$opts.Width=780;$opts.Height=580}
try {
& "$PSScriptRoot\window.ps1" @opts -Test {
    function Confirm-Target {
        $scenePeer.Check()
        if($scenePeer.Port -lt 1025 -or $scenePeer.Port -eq 4455){throw 'Test port not usable'}
        python -I -B -c "import json,sys,pathlib,sqlite3
with sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True) as c:
    obs=json.loads(c.execute('select json from settings where key=?',('obs',)).fetchone()[0])
    web=c.execute('select json from settings where key=?',('overlay',)).fetchone()
    if (obs['host'],obs['port']) != ('127.0.0.1',int(sys.argv[2])) or (web and json.loads(web[0])['enabled']):
        raise ValueError('Must use the owned peer with web output off')" $database $scenePeer.Port
        if($LASTEXITCODE){throw 'Saved address is not the isolated peer'}
    }
    function Check-Window {
        $capture=Get-LakeWindow 'DanmakuVoice · Overlay'
        Assert-LakeHandle $capture
        $state=Get-LakeState $capture
        if(!$state.visible -or $state.foreground -or $state.iconic -or [LakeWin]::Cloaked($capture) -or
           ($state.exstyle -band 0x40080) -or ([LakeWin]::GetWindowLongW($capture,-16) -band 0x40000000) -or
           !(Get-LakeState).foreground){throw 'Wrong capture or main window state'}
        $class=[LakeWin]::Class($capture)
        $file=[IO.Path]::GetFileName($bin)
        $escape={param($x) $x.Replace('#','#22').Replace(':','#3A')}
        $target="DanmakuVoice · Overlay:$(& $escape $class):$(& $escape $file)"
        $cfg=$scenePeer.Settings|ConvertFrom-Json
        if($cfg.window -cne $target -or $cfg.method -ne 2 -or $cfg.priority -ne 1 -or
           $cfg.cursor -ne $false -or $cfg.capture_audio -ne $false -or !$cfg.client_area -or
           $state.client[2] -ne 1280 -or $state.client[3] -ne 720){throw "Wrong WGC target, match priority, dimensions or cursor setting: $target"}
        Write-LakeTrace 'capture-target' @{settings=$cfg;overlay=$state;creates=$scenePeer.Creates;shows=$scenePeer.Shows}
        if($Probe){
            & $Probe $p.Id $capture.ToInt64() "$run\wgc-$($scenePeer.Sessions)" 820
            if($LASTEXITCODE){throw 'WGC failed'}
            $frames=@(Import-Csv "$run\wgc-$($scenePeer.Sessions)\frames.csv")
            if(!$frames.Count){throw 'No captured frames'}
            foreach($item in $frames){
                if($item.width -ne 1280 -or $item.height -ne 720 -or $item.invalidAlpha -ne '0' -or
                 $item.cornerInk -ne '0' -or [int]$item.partial -lt 1000 -or [int]$item.opaque -lt 50){
                    throw 'No usable overlay frame at the negotiated canvas size'
                }
            }
        }
    }
    function Invoke-Attach([string]$Page,[string]$Expected,[double]$Hit) {
        Confirm-Target
        $sessions=$scenePeer.Sessions
        $name='一键添加到 OBS'
        $btn=Find-LakeNode $name Button
        $rect=$btn.Current.BoundingRectangle
        $client=[LakeWin]::Client($h)
        if(!$btn.Current.IsEnabled -or $btn.Current.IsOffscreen -or $rect.Width -lt 115*($client.w/$Width) -or
            $rect.Height -lt 31*($client.w/$Width) -or $rect.Right -gt $client.x+$client.w -or
            $rect.Bottom -gt $client.y+$client.h){throw 'Placement action is not fully visible'}
        Invoke-LakeClick $name -Fraction $Hit -Delay 810
        [void](Find-LakeNode $Expected Text)
        [void](Find-LakeNode '本次已开启' Text)
        if($scenePeer.Sessions -ne $sessions+1){throw 'One explicit request must use one short lived connection'}
        Save-LakePage $Page
        Confirm-Target
    }
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开'
    Invoke-LakeClick '设置'
    Invoke-LakeClick 'OBS 叠加层'
    Save-LakePage home
    Invoke-LakeClick 'OBS 设置'
    Save-LakePage setup
    $port=@(Get-LakeEntries|Where-Object {$_.name -eq '端口' -and $_.kind -ne 'Text'})
    if($port.Count -ne 1){throw 'Missing port control'}
    Invoke-LakeClick '端口' $port[0].kind -Delay 290
    $selected=Find-LakeNode '端口' Spinner
    Save-LakePage selected
    $pat=$null
    if(!$selected.Current.HasKeyboardFocus){throw 'Port did not receive keyboard focus'}
    if($selected.TryGetCurrentPattern([Windows.Automation.TextPattern]::Pattern,[ref]$pat)){
        $value=$pat.DocumentRange.GetText(-1)
        $range=@($pat.GetSelection() | ForEach-Object {$_.GetText(-1)})
        if($value -cne '4455' -or $range -notcontains '4455'){throw 'Port was not selected'}
        Write-LakeTrace 'selected-port' @{text=$value;range=$range}
    }else{throw 'Cannot verify the selected range in the port control'}
    foreach($digit in ([string]$scenePeer.Port).ToCharArray()){Send-LakeKey ([int]$digit) 85}
    Invoke-LakeClick '保存 OBS 设置' -Delay 790
    Confirm-Target
    Save-LakePage ready
    Invoke-LakeClick '返回设置'
    if($scenePeer.Sessions -or (Get-LakeWindow 'DanmakuVoice · Overlay') -ne 0){throw 'Started a service or connected before the click'}
    Invoke-Attach placed '已在场景「月下」中' 0.07
    Check-Window
    Invoke-Attach repeat '已在场景「月下」中' 0.93
    if(!$scenePeer.Enabled -or $scenePeer.Creates -ne 1 -or $scenePeer.Shows -ne 1){throw 'Expected one visible source'}
    Invoke-LakeClick '关闭透明窗' -Delay 720
    if((Get-LakeWindow 'DanmakuVoice · Overlay') -ne 0){throw 'Window outlived session toggle'}
    $scenePeer.Enabled=$false
    $scenePeer.Conflict=$true
    Invoke-Attach conflict '请先隐藏场景中的旧网页叠加层' 0.5
    $scenePeer.Conflict=$false
    $scenePeer.DisableWgc=$true
    Invoke-Attach unavailable 'OBS 不支持 Windows 图形捕获' 0.67
    if($scenePeer.Enabled -or $scenePeer.Shows -ne 1){throw 'Exposed the wrong source'}
    $scenePeer.DisableWgc=$false
    Invoke-Attach restored '已在场景「月下」中' 0.44
    Check-Window
    if(!$scenePeer.Enabled -or $scenePeer.Creates -ne 1 -or $scenePeer.Shows -ne 2){throw 'Wrong reactivation'}
    # The full preview has its own actionable header. Re-applying an
    # existing target must not create a browser input or another HWND.
    $same=Get-LakeWindow 'DanmakuVoice · Overlay'
    Invoke-LakeClick '调整画面' -Delay 680
    $scenePeer.Enabled=$false
    $previewButton='＋  添加到 OBS'
    foreach($fraction in 0.09,0.91) {
        Confirm-Target
        $sessions=$scenePeer.Sessions
        $button=Find-LakeNode $previewButton Button
        $box=$button.Current.BoundingRectangle
        $client=[LakeWin]::Client($h)
        $scale=$client.w/$Width
        if(!$button.Current.IsEnabled -or $button.Current.IsOffscreen -or
            $box.Width -lt 100*$scale -or $box.Height -lt 31*$scale -or
            $box.Left -lt $client.x -or $box.Top -lt $client.y -or
            $box.Right -gt $client.x+$client.w -or $box.Bottom -gt $client.y+$client.h) {
            throw 'Preview placement button outside the client or undersized'
        }
        Invoke-LakeClick $previewButton -Fraction $fraction -Delay 780
        [void](Find-LakeNode '已在场景「月下」中' Text)
        if($scenePeer.Sessions -ne $sessions+1 -or !$scenePeer.Enabled -or
           $scenePeer.Creates -ne 1 -or $scenePeer.Shows -ne 3 -or
           (Get-LakeWindow 'DanmakuVoice · Overlay') -ne $same) {
            throw 'Preview placement duplicated the capture or missed the scene'
        }
        Save-LakePage "preview-$($scenePeer.Sessions)"
    }
    Check-Window
    Invoke-LakeClick '返回设置' -Delay 620
    [void](Find-LakeNode '本次已开启' Text)
    Invoke-LakeClick '关闭透明窗'
    Invoke-LakeClick '关闭设置'
    Write-LakeTrace 'placement' @{sessions=$scenePeer.Sessions;creates=$scenePeer.Creates;shows=$scenePeer.Shows;requests=$scenePeer.Requests.ToArray()}
    $scenePeer.Check()
}
} finally { $scenePeer.Dispose() }
