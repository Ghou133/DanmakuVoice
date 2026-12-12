#requires -Version 7.0
# No desktop, live process or user profile. The PNGs are test inputs.
param([Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
. "$PSScriptRoot\image-evidence.ps1"
$run=(New-Item -ItemType Directory -Path $OutputDirectory).FullName
$set=(New-Item -ItemType Directory -Path "$run\transition").FullName
$bitmap=[Drawing.Bitmap]::new(100,80)
try {
    $graphics=[Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.Clear([Drawing.Color]::Black)
        $bitmap.Save("$run\blank.png",[Drawing.Imaging.ImageFormat]::Png)
        $graphics.DrawRectangle([Drawing.Pens]::Red,0,0,99,79)
        $bitmap.Save("$set\000.png",[Drawing.Imaging.ImageFormat]::Png)
        $graphics.FillRectangle([Drawing.Brushes]::CornflowerBlue,10,10,30,60)
        $bitmap.Save("$run\window.png",[Drawing.Imaging.ImageFormat]::Png)
        $bitmap.Save("$set\001.png",[Drawing.Imaging.ImageFormat]::Png)
    } finally {$graphics.Dispose()}
} finally {$bitmap.Dispose()}
foreach($name in 'blank','window','hidden') {
    @{visible=($name -ne 'hidden');iconic=$false}|ConvertTo-Json|Set-Content "$run\$name.json"
    @{kind='page';details=$name}|ConvertTo-Json -Compress|Add-Content "$run\actions.jsonl"
}
@{kind='capture';details=@{name='transition';stage='stopped';count=2}}|
    ConvertTo-Json -Compress|Add-Content "$run\actions.jsonl"
@(@{file='000.png'},@{file='001.png'})|ConvertTo-Json|Set-Content "$set\frames.json"
$r=Get-LakeImageEvidence $run
if($r.images -ne 2 -or $r.frames -ne 2 -or ($r.blank -join ',') -cne 'blank.png,transition/000.png'){
    throw 'Black or border-only frame was counted, or a valid frame was rejected.'
}
@(@{file='000.png'},@{file='002.png'})|ConvertTo-Json|Set-Content "$set\frames.json"
try{
    $null=Get-LakeImageEvidence $run
    throw 'Missing frame accepted'
}catch{
    if($_.Exception.Message -cne 'Missing transition/001.png'){throw}
}
'Blank frame, border only, hidden, missing and painted image cases passed.'
