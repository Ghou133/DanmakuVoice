# Dot-source in window.ps1's Test block. This samples only the isolated
# client's backing surface. Do not use the resulting times as frame times.
function Save-LakeSequence(
    [Parameter(Mandatory)][string]$Name,
    [Parameter(Mandatory)][int]$DurationMs,
    [Parameter(Mandatory)][scriptblock]$Action,
    [hashtable]$During=@{}, [int]$MaxWidth=1040, [int]$IntervalMs=16
) {
    Assert-LakeHandle
    if($DurationMs -lt 1 -or $DurationMs -gt 8000 -or $IntervalMs -lt 10){ throw 'Invalid capture duration or cadence' }
    $out=(New-Item -ItemType Directory -Path (Join-Path $run $Name) -ErrorAction Stop).FullName
    $r=[LakeWin]::Client($h)
    $w=[Math]::Min($r.w,$MaxWidth)
    $height=[int]($r.h*$w/$r.w)
    $bitmap=[Drawing.Bitmap]::new($r.w,$r.h,[Drawing.Imaging.PixelFormat]::Format32bppRgb)
    $g=[Drawing.Graphics]::FromImage($bitmap)
    $frames=[Collections.Generic.List[object]]::new()
    $later=[Collections.Generic.Queue[int]]::new()
    foreach($ms in ($During.Keys | Sort-Object)){ $later.Enqueue($ms) }
    $ticks=[Diagnostics.Stopwatch]::new()
    $next=0
    $index=0
    try {
        $ticks.Start()
        Write-LakeTrace 'capture' @{name=$Name; stage='starting'}
        while($ticks.ElapsedMilliseconds -lt $DurationMs -and $index -lt 150){
            while($later.Count -and $ticks.ElapsedMilliseconds -ge $later.Peek()){
                $when=$later.Dequeue()
                Write-LakeTrace 'step' @{name=$Name;actual=$ticks.ElapsedMilliseconds;target=$when}
                & $During[$when]
            }
            Assert-LakeHandle
            if([LakeWin]::IsIconic($h) -or ![LakeWin]::IsWindowVisible($h)){throw 'Test window is hidden'}
            $sampleStart=$ticks.Elapsed.TotalMilliseconds
            $device=$g.GetHdc()
            try{if(![LakeWin]::PrintWindow($h,$device,3)){throw 'PrintWindow failed'}}finally{$g.ReleaseHdc($device)}
            $sampleEnd=$ticks.Elapsed.TotalMilliseconds
            $copy=[Drawing.Bitmap]::new($bitmap,$w,$height)
            $frames.Add([pscustomobject]@{image=$copy;info=[ordered]@{
                start_ms=[Math]::Round($sampleStart,2); end_ms=[Math]::Round($sampleEnd,2)
                foreground=([LakeWin]::GetForegroundWindow() -eq $h)
                file=('{0:d3}.png' -f $index)
            }})
            if(!$index){
                & $Action
                Write-LakeTrace 'step' @{name=$Name;actual=$ticks.ElapsedMilliseconds;target=0}
            }
            $index++
            $next=[Math]::Max([long]($next+$IntervalMs),$ticks.ElapsedMilliseconds)
            if($ticks.ElapsedMilliseconds -lt $next){
                [Threading.Thread]::Sleep([int]($next-$ticks.ElapsedMilliseconds))
            }
        }
        Write-LakeTrace 'capture' @{name=$Name;stage='stopped';count=$index;ms=$ticks.ElapsedMilliseconds}
        foreach($f in $frames){
            $f.image.Save((Join-Path $out $f.info.file),[Drawing.Imaging.ImageFormat]::Png)
        }
        $frames.info | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath "$out\frames.json"
        if($later.Count){throw 'Not all transitions executed'}
        if($frames.Count -lt 3){throw 'Insufficient samples'}
    } finally {
        foreach($f in $frames){$f.image.Dispose()}
        $g.Dispose()
        $bitmap.Dispose()
    }
}
