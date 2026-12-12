#requires -Version 7.0
# Ship path, no arguments or prewritten profile. All settings by visible hits.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,
      [switch]$English,[switch]$Mist,[switch]$Narrow)
$ErrorActionPreference='Stop'
if(Test-Path -LiteralPath $OutputDirectory){throw 'Use a fresh gallery directory'}
$pass=@{Exe=$Exe;OutputDirectory=$OutputDirectory;Mode='Direct';Visible=$true}
if($Narrow){$pass.Width=780;$pass.Height=580}
& "$PSScriptRoot\window.ps1" @pass -Test {
    function Get-GalleryLabel([string]$Chinese,[string]$Other){if($English){$Other}else{$Chinese}}
    $open=Get-GalleryLabel '设置' 'Settings'
    $close=Get-GalleryLabel '关闭设置' 'Close settings'
    $back=Get-GalleryLabel '返回设置' 'Back to settings'
    $night=Get-GalleryLabel '切换到日间' 'Switch to daytime'
    $day=Get-GalleryLabel '切换到夜间' 'Switch to nighttime'
    $language=Get-GalleryLabel 'zh' 'en'
    $theme=if($Mist){'mist'}else{'night'}
    $tag="$language-$theme"
    $r=[LakeWin]::Client($h)
    $scale=[LakeWin]::GetDpiForWindow($h)/96
    if([math]::Abs($r.w/$scale-$Width) -gt 0.5 -or [math]::Abs($r.h/$scale-$Height) -gt 0.5){throw 'Unexpected gallery viewport'}
    Set-LakeFront
    Save-LakePage welcome
    Invoke-LakeClick '进入湖面，下次直接打开'
    Invoke-LakeClick '设置'
    Invoke-LakeClick '通用'
    $target=if($Mist){'晨雾'}else{'夜幕'}
    Invoke-LakeClick $target RadioButton -Delay 1250
    if($English){Invoke-LakeClick 'English' -Delay 730}
    Invoke-LakeClick $close -Delay 710
    $themeLabel=if($Mist){$day}else{$night}
    [void](Find-LakeNode $themeLabel Button)
    Save-LakePage "$tag-lake"
    Invoke-LakeClick $open -Delay 1450
    Save-LakePage "$tag-settings"
    $targets=@(
        @('rules','播报规则','Speech rules','播报哪些消息','Messages to announce'),
        @('voices','声音','Voices','选择声音服务','Choose a service'),
        @('obs','OBS 叠加层','OBS overlay','打开透明窗','Open overlay window'),
        @('readings','观众与读法','Viewers & readings','添加观众','Add viewer'),
        @('room','直播间','Live room','查看首次引导','Setup guide'),
        @('general','通用','General','关于','About')
    )
    foreach($page in $targets){
        $label=Get-GalleryLabel $page[1] $page[2]
        $child=Get-GalleryLabel $page[3] $page[4]
        Invoke-LakeClick $label -Delay 795
        Save-LakePage "$tag-$($page[0])"
        [void](Find-LakeNode $child Button)
        if($page[0] -eq 'general'){
            Invoke-LakeClick $child -Delay 670
            Save-LakePage "$tag-about"
            Invoke-LakeClick $back -Delay 640
            [void](Find-LakeNode $child Button)
        }
        Invoke-LakeClick $back -Delay 760
        [void](Find-LakeNode $label Button)
    }
    Invoke-LakeClick $close -Delay 650
    [void](Find-LakeNode $themeLabel Button)
    Save-LakePage "$tag-returned"

    # Compare the sky to the left of the caption controls. A few sparkles
    # may move, but opening Voices must not replace the whole strip.
    $reference=$null
    foreach($file in @('lake','settings','rules','voices','obs','readings','room','general','about','returned')){
        $bmp=[Drawing.Bitmap]::new("$run\$tag-$file.png")
        $rgb=@(0,0,0)
        try{
            foreach($x in 64..95){
                foreach($y in 16..23){
                    $px=$bmp.GetPixel([int]($x*$scale),[int]($y*$scale))
                    $rgb[0]+=$px.R; $rgb[1]+=$px.G; $rgb[2]+=$px.B
                }
            }
        }finally{$bmp.Dispose()}
        $avg=@($rgb|ForEach-Object {$_/256})
        Write-LakeTrace 'sky' @{page=$file;rgb=$avg}
        if(!$reference){$reference=$avg}
        foreach($i in 0..2){
            if([Math]::Abs($avg[$i]-$reference[$i]) -gt 4){throw "Discontinuous title bar on $file"}
        }
    }
}
