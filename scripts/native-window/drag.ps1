#requires -Version 7
# Send to this test copy only. No global input, cursor movement, focus
# changes or cross-process hooks. Verify the pressed window's capture.
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class LakeDrag {
    [StructLayout(LayoutKind.Sequential)]
    struct Gui {
        public uint size, flags;
        public IntPtr active, focus, capture, menuOwner, moveSize, caret;
        public int left, top, right, bottom;
    }
    [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread, ref Gui gui);
    public static bool Captured(uint thread, IntPtr h) {
        var gui = new Gui { size=(uint)Marshal.SizeOf<Gui>() };
        if(thread==0 || !GetGUIThreadInfo(thread, ref gui))
            throw new Exception("Cannot read the test window capture state");
        return gui.capture==h;
    }
}
"@
function Assert-LakeDragCapture([bool]$Expected) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-LakeHandle $h
        if([LakeWin]::GetForegroundWindow() -ne $h){throw 'Main window lost the foreground during drag'}
        $captured=[LakeDrag]::Captured([LakeWin]::ThreadId($h),$h)
        if($captured -eq $Expected){break}
        Start-Sleep -Milliseconds 10
    } while($timer.ElapsedMilliseconds -lt 600)
    Write-LakeTrace 'drag-capture' @{expected=$Expected;captured=$captured;hwnd=$h.ToInt64();ms=$timer.ElapsedMilliseconds}
    if($captured -ne $Expected){throw 'Test window did not complete the drag capture transition'}
}
function Set-LakeDragClient {
    Assert-LakeHandle $h
    if([LakeWin]::GetForegroundWindow() -ne $h){throw 'Test client not in front'}
    # TrackMouseEvent uses the physical pointer even though messages are
    # directed at a private HWND. Reposition that window if needed. Never
    # move the user pointer or log its location.
    $client=[LakeWin]::Client($h)
    $inside=[Drawing.Rectangle]::new($client.x,$client.y,$client.w,$client.h)
    $where=[Windows.Forms.Cursor]::Position
    $was=$inside.Contains($where)
    if(!$was){
        $area=[Windows.Forms.Screen]::FromHandle($h).Bounds
        if(!$area.Contains($where)){throw 'Drag client and pointer are on different displays'}
        $left=[Math]::Clamp([int]($where.X-$client.w/2),[int]$area.Left,[int]($area.Right-$client.w))
        $top=[Math]::Clamp([int]($where.Y-$client.h/2),[int]$area.Top,[int]($area.Bottom-$client.h))
        if(![LakeWin]::SetWindowPos($h,0,$left,$top,0,0,0x15)){throw 'Cannot reposition the drag client'}
        Start-Sleep -Milliseconds 330
    }
    $now=[LakeWin]::Client($h)
    $ok=[Drawing.Rectangle]::new($now.x,$now.y,$now.w,$now.h).Contains([Windows.Forms.Cursor]::Position)
    Write-LakeTrace 'drag-client' @{insideBefore=$was;insideNow=$ok;hwnd=$h.ToInt64()}
    if(!$ok -or $client.w -ne $now.w -or $client.h -ne $now.h){throw 'Pointer outside the test client or size changed'}
}
function Invoke-LakeDrag([int]$StartPoint,[int]$EndPoint,[scriptblock]$WhileHeld,[switch]$HoverBack) {
    Assert-LakeDragCapture $false
    $client=[LakeWin]::Client($h)
    foreach($pt in @($StartPoint,$EndPoint)){
        if($pt -lt 0 -or ($pt -shr 16) -ge $client.h -or ($pt -band 65535) -ge $client.w){
            throw 'Drag outside the test client'
        }
    }
    Send-LakeMessage 0x200 0 $StartPoint
    Send-LakeMessage 0x201 1 $StartPoint
    try {
        Start-Sleep -Milliseconds 125
        Assert-LakeDragCapture $true
        Send-LakeMessage 0x200 1 $EndPoint
        Start-Sleep -Milliseconds 145
        Assert-LakeDragCapture $true
        if($WhileHeld){& $WhileHeld}
    } finally {
        Send-LakeMessage 0x202 0 $EndPoint
        # Reproduce a hover queued on capture release, without moving the
        # system pointer or sending input outside the same checked client.
        if($HoverBack){Send-LakeMessage 0x200 0 $StartPoint}
    }
    Assert-LakeDragCapture $false
}
