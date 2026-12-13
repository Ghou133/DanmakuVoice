#requires -Version 7.0
# Invoke once per mode with a fresh directory. Optional Windows SDK probe
# captures only this process's overlay. No OBS, installed copies or live users.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [ValidateSet('Account','Offline','Temporary','Direct')][string]$Mode='Direct',
    [string]$Probe,
    [string]$Page='OBS 叠加层',
    [int]$Width=1040, [int]$Height=740
)
$ErrorActionPreference='Stop'
& "$PSScriptRoot\window.ps1" -Mode $Mode -Exe $Exe -OutputDirectory $OutputDirectory -Width $Width -Height $Height -Visible -Test {
    function Assert-Output([string]$name,[switch]$Capture) {
        $overlay=Get-LakeWindow 'DanmakuVoice · Overlay'
        Assert-LakeHandle $overlay
        $s=Get-LakeState $overlay
        $s['cloaked']=[LakeWin]::Cloaked($overlay)
        $s['rightmostPixel']=[LakeWin]::GetSystemMetrics(76)+[LakeWin]::GetSystemMetrics(78)-1
        $owner=[LakeWin]::GetWindow($overlay,4)
        Assert-LakeHandle $owner
        $s['ownerHidden']=![LakeWin]::IsWindowVisible($owner)
        $s['style']=[LakeWin]::GetWindowLongW($overlay,-16)
        $s['ownerClass']=[LakeWin]::Class($owner)
        $s['rootIsSelf']=([LakeWin]::GetAncestor($overlay,3) -eq $overlay)
        $s['rootIsMain']=([LakeWin]::GetAncestor($overlay,3) -eq $h)
        $s['separateOwner']=([LakeWin]::GetAncestor($overlay,3) -eq $owner -and $owner -ne $h)
        $s['lastActive']=([LakeWin]::GetLastActivePopup($owner) -eq $overlay)
        Write-LakeTrace "verify-$name" @{overlay=$s;main=Get-LakeState}
        if(!$s.visible -or $s.iconic -or $s.foreground -or $s.cloaked -or $s.client[0] -le $s.rightmostPixel -or
            !$s.ownerHidden -or !$s.separateOwner -or $s.lastActive -or
            ($s.exstyle -band 0x08000020) -ne 0x08000020 -or ($s.exstyle -band 0x40080) -or
            ([LakeWin]::GetWindowLongW($overlay,-16) -band 0x40000000)) {
            throw 'Not an off-desktop, nonactivating, owned, capturable window'
        }
        if($Capture -and $Probe) {
            & $Probe $p.Id $overlay.ToInt64() "$run\$name" 650
            if($LASTEXITCODE){throw "Graphics Capture failed ($LASTEXITCODE)"}
            $frame=Import-Csv "$run\$name\frames.csv" | Select-Object -Last 1
            Write-LakeTrace "capture-$name" $frame
            if(!$frame -or $frame.width -ne 1920 -or $frame.height -ne 1080 -or
                $frame.invalidAlpha -ne '0' -or $frame.cornerInk -ne '0' -or
                [int]$frame.alpha0 -lt 1000000 -or [int]$frame.partial -lt 1000 -or [int]$frame.opaque -lt 50){
                throw "Artwork or alpha missing from $name"
            }
        }
    }
    Set-LakeFront
    $skip=Get-LakeNodes | Where-Object {$_.Current.Name -like '进入湖面*'} | Select-Object -First 1
    if($skip){Invoke-LakeClick $skip.Current.Name}
    Invoke-LakeClick '设置'
    Invoke-LakeClick $Page
    Save-LakePage obs
    function Assert-OverlayRow([bool]$open) {
        $name=if($open){'关闭透明窗'}else{'打开透明窗'}
        $description=if($open){'本次已开启'}else{'本次未开启'}
        $action=(Find-LakeNode $name Button).Current
        $r=$action.BoundingRectangle
        $client=[LakeWin]::Client($h)
        $dpi=[LakeWin]::GetDpiForWindow($h)/96
        if(!$action.IsEnabled -or $action.IsOffscreen -or $r.Width -lt 309*$dpi -or $r.Height -lt 50*$dpi -or
            $r.Left -lt $client.x -or $r.Top -lt $client.y -or $r.Right -gt $client.x+$client.w -or $r.Bottom -gt $client.y+$client.h){
            throw "Incomplete session switch $name"
        }
        foreach($label in $description,'DanmakuVoice · Overlay'){
            $text=(Find-LakeNode $label Text).Current
            if($text.IsOffscreen -or !$r.Contains($text.BoundingRectangle)){throw "Missing session detail $label"}
        }
        Write-LakeTrace 'switch-row' @{name=$name;description=$description;width=$r.Width/$dpi;height=$r.Height/$dpi}
    }
    foreach($pass in 1,2) {
        if((Get-LakeWindow 'DanmakuVoice · Overlay') -ne 0){throw 'Unexpected output before toggle'}
        Assert-OverlayRow $false
        $edge=if($pass -eq 1){0.94}else{0.045}
        Invoke-LakeClick '打开透明窗' -Fraction $edge -Delay 740
        Assert-OverlayRow $true
        [void](Find-LakeNode '关闭透明窗' Button)
        if(!(Get-LakeState).foreground){throw 'Lost foreground during activation'}
        Assert-Output "normal-$pass" -Capture
        if($pass -eq 1) {
            Save-LakePage opened
            Invoke-LakeClick '关闭设置'
            [void][LakeWin]::ShowWindow($h,6)
            Start-Sleep -Milliseconds 580
            if(!(Get-LakeState).iconic){throw 'Main window not minimized'}
            Assert-Output minimized -Capture
            [void][LakeWin]::ShowWindow($h,9)
            Start-Sleep -Milliseconds 540
            Send-LakeTray 3
            if((Get-LakeState).visible){throw 'Main window still visible'}
            Assert-Output tray -Capture
            Send-LakeTray 1
            Set-LakeFront
            Assert-LakeKeyboardFocus 'restored-from-tray'
            Invoke-LakeClick '设置'
            Invoke-LakeClick $Page
        }
        Invoke-LakeClick '关闭透明窗' -Fraction (1-$edge) -Delay 640
        Assert-OverlayRow $false
        if((Get-LakeWindow 'DanmakuVoice · Overlay') -ne 0){throw 'Still active after closing'}
        [void](Find-LakeNode '打开透明窗' Button)
    }
    Save-LakePage stopped
    Invoke-LakeClick '关闭设置'
    Save-LakePage lake
}
