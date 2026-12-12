#requires -Version 7.0
# Check the captured PNGs *after* the isolated process exits. PrintWindow
# returning true does not imply a GPU surface was available to Windows.
# Never capture the desktop or change display settings when a frame is blank.
Add-Type -AssemblyName System.Drawing.Common
function Test-LakeClientPixels([string]$Path) {
    $image=[Drawing.Bitmap]::new($Path)
    try {
        # Ignore window borders. Only claim that actual client pixels exist,
        # never that their layout, text or animation is correct.
        $first=$null
        foreach($iy in 1..15) {
            foreach($ix in 1..19) {
                $pixel=$image.GetPixel([int]($image.Width*$ix/20),[int]($image.Height*$iy/16))
                if(!$pixel.A){continue}
                $rgb=$pixel.ToArgb() -band 0xffffff
                if($null -eq $first){$first=$rgb}
                elseif($first -ne $rgb){return $true}
            }
        }
        return $false
    } finally {$image.Dispose()}
}

function Get-LakeImageEvidence([string]$Run) {
    $summary=[ordered]@{images=0;frames=0;blank=@()}
    $events=Get-Content -LiteralPath (Join-Path $Run 'actions.jsonl') | ConvertFrom-Json
    $pages=$events|Where-Object kind -eq page|ForEach-Object details|Sort-Object -Unique
    foreach($name in $pages) {
        if($name -notmatch '^[\p{L}\p{N}_-]+$'){throw 'Invalid test page name'}
        $state=Get-Content -LiteralPath (Join-Path $Run "$name.json") -Raw | ConvertFrom-Json
        if(!$state.visible -or $state.iconic){continue}
        $summary.images++
        if(!(Test-LakeClientPixels (Join-Path $Run "$name.png"))){$summary.blank+="$name.png"}
    }
    $captures=$events|Where-Object {$_.kind -eq 'capture' -and $_.details.stage -eq 'stopped'}
    foreach($evt in $captures){
        $label=$evt.details.name
        if($label -cnotmatch '^[A-Za-z0-9_-]+$'){throw 'Invalid test sequence name'}
        $folder=Join-Path $Run $label
        $frames=@(Get-Content -LiteralPath (Join-Path $folder 'frames.json') -Raw | ConvertFrom-Json)
        if(!$frames.Count -or $frames.Count -ne $evt.details.count){throw "Incomplete sequence $label"}
        for($index=0;$index -lt $frames.Count;$index++) {
            $name='{0:d3}.png' -f $index
            if($frames[$index].file -cne $name){throw "Missing $label/$name"}
            $summary.frames++
            if(!(Test-LakeClientPixels (Join-Path $folder $name))){$summary.blank+="$label/$name"}
        }
    }
    return [pscustomobject]$summary
}
