# Compose local QA evidence from owned HWND captures, without recoloring.
[CmdletBinding()]
param([Parameter(Mandatory)][string[]]$Paths,[Parameter(Mandatory)][string]$Destination,
    [int]$Columns=3,[int]$PanelWidth=400,[int]$TargetWidth=400,[int]$TargetHeight=740,[string[]]$Labels,[int]$Dpi=192,
    [int]$FromRight=0,[int]$FromBottom=0,[int]$PanelHeight=0)
$ErrorActionPreference='Stop'
if($Columns -le 0 -or $TargetWidth -le 0 -or $TargetHeight -le 0 -or $Dpi -le 0 -or
   $FromRight -lt 0 -or $FromBottom -lt 0 -or ($Labels -and $Labels.Count -ne $Paths.Count)){
   throw 'Invalid sheet dimensions or labels'
}
if(Test-Path -LiteralPath $Destination){throw 'Choose a new sheet destination'}
Add-Type -AssemblyName System.Drawing.Common
$header=if($Labels){30}else{0}
$rows=[int][Math]::Ceiling($Paths.Count/$Columns)
$canvas=[Drawing.Bitmap]::new(($TargetWidth+2)*$Columns,($TargetHeight+$header+2)*$rows,[Drawing.Imaging.PixelFormat]::Format24bppRgb)
$graphics=[Drawing.Graphics]::FromImage($canvas)
$font=[Drawing.Font]::new('Microsoft YaHei UI',10)
try{
    $graphics.Clear([Drawing.Color]::FromArgb(36,38,54))
    $graphics.InterpolationMode=[Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $graphics.PixelOffsetMode=[Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    for($i=0;$i -lt $Paths.Count;$i++){
        $source=[Drawing.Image]::FromFile((Resolve-Path -LiteralPath $Paths[$i]).Path)
        try{
            $px=($i%$Columns)*($TargetWidth+2)
            $py=[int][Math]::Floor($i/$Columns)*($TargetHeight+$header+2)
            if($Labels){$graphics.DrawString($Labels[$i],$font,[Drawing.Brushes]::White,[float]($px+8),[float]($py+5))}
            $right=$source.Width-[int]($FromRight*$Dpi/96)
            $bottom=$source.Height-[int]($FromBottom*$Dpi/96)
            if($right -le 0 -or $bottom -le 0){throw 'Requested region outside client'}
            $region=$right
            $height=$bottom
            if($PanelHeight -gt 0){$height=[Math]::Min($height,[int]($PanelHeight*$Dpi/96))}
            if($PanelWidth -gt 0){$region=[Math]::Min($region,[int]($PanelWidth*$Dpi/96))}
            $s=[Math]::Min(($TargetWidth/$region),($TargetHeight/$height))
            $target=[Drawing.Rectangle]::new($px,($py+$header),[int]($s*$region),[int]($s*$height))
            $graphics.DrawImage($source,$target,($right-$region),($bottom-$height),$region,$height,[Drawing.GraphicsUnit]::Pixel)
        }finally{$source.Dispose()}
    }
    $canvas.Save($Destination,[Drawing.Imaging.ImageFormat]::Png)
}finally{$font.Dispose();$graphics.Dispose();$canvas.Dispose()}
