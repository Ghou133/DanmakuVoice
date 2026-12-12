#requires -Version 7.0
# Only a new --qa-resident profile. Use a fixed picker result and a separate
# memory output to exercise the shipped import, decoder, controls and store.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,
      [switch]$Narrow)
$ErrorActionPreference='Stop'
if(Test-Path -LiteralPath $OutputDirectory){throw 'Use a fresh keyword directory'}
$saved=@{home=$null;db=$null;hash=$null}
function Assert-KeywordState([string]$Trigger,[string]$ExpectedHash){
    Assert-LakeHandle
    if(![IO.Path]::IsPathFullyQualified($saved.home) -or
       [IO.Path]::GetRelativePath($root,$saved.home) -cnotmatch '^run-\d{8}-\d{6}-\d{3}\\resident$' -or
       $saved.db -cne (Join-Path $saved.home 'DanmakuVoice-native-internal\danmakuvoice.sqlite3')){throw 'Unexpected private audio profile'}
    python -B -c "import json,sys,pathlib,sqlite3,hashlib
p=pathlib.Path(sys.argv[1])
with sqlite3.connect(p.as_uri()+'?mode=ro',uri=True) as c:
    state=json.loads(c.execute('SELECT json FROM settings WHERE key=?',('rules',)).fetchone()[0])
    assets=c.execute('SELECT id,relative_path,sha256 FROM assets').fetchall()
    assert len(assets)==1 and state['default_preset_id']=='memory'
    asset,file,stored=assets[0]
    data=(p.parent/file).resolve(strict=True)
    assert data.parent==(p.parent/'assets').resolve() and data.is_file()
    assert stored==hashlib.sha256(data.read_bytes()).hexdigest()==sys.argv[3].lower()
    assert state['sounds']==([] if sys.argv[2]=='-' else [{'asset_id':asset,'trigger':sys.argv[2]}])" $saved.db $Trigger $ExpectedHash
    if($LASTEXITCODE){throw "Stored keyword, preset or managed audio mismatch at $Trigger"}
    Write-LakeTrace 'audio-readback' @{trigger=$Trigger;sha256=$ExpectedHash}
}
function Get-KeyTop([string]$Name){
    $button=Find-LakeNode $Name Button
    $dims=$button.Current.BoundingRectangle
    $scale=[LakeWin]::GetDpiForWindow($h)/96.
    $r=[LakeWin]::Client($h)
    if($button.Current.IsOffscreen -or $dims.Height -lt 29*$scale -or $dims.Top -lt $r.y+100*$scale -or
       $dims.Bottom -gt ($r.y+$r.h-30*$scale) -or $dims.Left -lt $r.x -or $dims.Right -gt ($r.x+$r.w)){
        throw "Button $Name too small or clipped"
    }
    ($dims.Top-$r.y)/$scale
}
$driver=Join-Path $PSScriptRoot 'resident.ps1'
$launch=@{Exe=$Exe;OutputDirectory=$OutputDirectory;Mode='Bench';Visible=$true}
if($Narrow){$launch.Width=780;$launch.Height=580}
& "$PSScriptRoot\window.ps1" @launch -Prepare {
    if($Mode -ne 'Bench' -or $si.ArgumentList.Count -ne 2 -or
       $si.ArgumentList[0] -cne '--qa-resident' -or $si.ArgumentList[1] -cne $profileRoot -or
       $profileRoot -cne (Join-Path $run 'resident') -or (Test-Path -LiteralPath $profileRoot)){
        throw 'Expected a new resident launch'
    }
    $si.Environment['DV_QA_AUDIO_RESIDENT_ROOT_V1']=$profileRoot
} -Test {
    . $driver
    function Get-PreviewCount {
        $res=Send-ResidentCommand @{audio_report=$true}
        if($null -eq $res.nonzero_samples){throw 'Build missing resident audio probe'}
        [long]$res.nonzero_samples
    }
    function New-PreviewFile([int]$Pitch){
        Assert-LakeHandle
        if($profileRoot -cne (Join-Path $run 'resident') -or !(Test-Path -LiteralPath $database) -or
           ((Get-Item -LiteralPath $profileRoot).Attributes -band [IO.FileAttributes]::ReparsePoint)){
            throw 'Wrong keyword profile'
        }
        $track=Join-Path $profileRoot 'Silver moon over the lake · 漂浮在星河里的小水滴.wav'
        python -B -c "import math,struct,sys,wave
with wave.open(sys.argv[1],'wb') as w:
    w.setparams((1,2,24000,0,'NONE','NONE'))
    w.writeframes(b''.join(struct.pack('<h',int(9000*math.sin(2*math.pi*int(sys.argv[2])*n/24000))) for n in range(48000)))" $track $Pitch
        if($LASTEXITCODE){throw 'Could not create isolated tone'}
        (Get-FileHash -LiteralPath $track).Hash
    }
    Set-LakeFront
    if((Get-PreviewCount) -ne 0){throw 'Nonempty sink at start'}
    $saved.home=$profileRoot
    $saved.db=$database
    $first=New-PreviewFile 587
    Invoke-LakeClick '设置'
    Invoke-LakeClick '播报规则'
    Invoke-LakeClick '关键词音效'
    Save-LakePage start
    Invoke-LakeClick '从电脑选择音频' -Delay 740
    Save-LakePage imported
    Assert-KeywordState '-' $first
    Invoke-LakeClick '添加关键词'
    Save-LakePage empty
    if((Find-LakeNode '保存规则' Button).Current.IsEnabled){throw 'Cannot approve an empty keyword'}
    $positions=@((Get-KeyTop '试听音效'))
    Invoke-LakeClick '关键词' Edit
    foreach($key in 77,79,79,78){Send-LakeKey $key 35}
    Save-LakePage typed
    $positions+=Get-KeyTop '试听音效'
    Invoke-LakeClick '试听音效' -Delay 620
    Save-LakePage playing
    $positions+=Get-KeyTop '试听音效'
    Invoke-LakeClick '停止试听' -Delay 510
    Save-LakePage cancelled
    [void](Find-LakeNode '已停止试听' Text)
    $positions+=Get-KeyTop '试听音效'
    $short=Get-PreviewCount
    Write-LakeTrace 'cancelled-samples' $short
    Invoke-LakeClick '试听音效' -Delay 3000
    $full=(Get-PreviewCount)-$short
    Write-LakeTrace 'completed-samples' $full
    Save-LakePage played
    [void](Find-LakeNode '试听完成' Text)
    $positions+=Get-KeyTop '试听音效'
    $variation=$positions|Measure-Object -Minimum -Maximum
    Write-LakeTrace 'preview-position' $positions
    if($variation.Maximum-$variation.Minimum -gt 1){throw 'The live editor shifted while typing or playing'}
    if($full -lt 47000 -or $full -gt 48000 -or $short -le 0 -or $short -ge ($full*0.85)){throw "Wrong decoded output $short / $full"}
    Assert-KeywordState '-' $first
    Invoke-LakeClick '保存规则' -Delay 680
    Save-LakePage saved
    Assert-KeywordState 'moon' $first
    if((Find-LakeNode '移除素材' Button).Current.IsEnabled){throw 'A linked file must remain locked'}
    if(Get-LakeEntries|Where-Object {$_.name -in '试听完成','关键词规则已保存。'}){throw 'Stale or duplicate receipts'}
    foreach($name in '试听音效','编辑','移除此规则','替换文件','移除素材'){[void](Get-KeyTop $name)}
    Invoke-LakeClick '移除此规则' -Fraction 0.7
    Save-LakePage unbound
    Assert-KeywordState '-' $first
    Invoke-LakeClick '移除素材'
    Save-LakePage confirm
    Invoke-LakeClick '取消'
    Assert-KeywordState '-' $first
    Invoke-LakeClick '撤销' -Delay 670
    Save-LakePage undone
    Assert-KeywordState 'moon' $first
    Invoke-LakeClick '编辑'
    Invoke-LakeClick '关键词' Edit
    Send-LakeKey 35
    Send-LakeKey 65
    Invoke-LakeClick '放弃编辑'
    Assert-KeywordState 'moon' $first
    $saved.hash=New-PreviewFile 740
    if($first -eq $saved.hash){throw 'Expected a second, different tone'}
    Invoke-LakeClick '替换文件' -Fraction 0.24 -Delay 720
    Assert-KeywordState 'moon' $saved.hash
    Save-LakePage replaced
}
# Reopen only the test database, with both the fake picker and memory sink off.
& "$PSScriptRoot\window.ps1" @launch -Reopen -Prepare {
    if($Mode -ne 'Bench' -or $si.ArgumentList[0] -cne '--qa-resident' -or
       [IO.Path]::GetRelativePath($root,$saved.home) -cnotmatch '^run-\d{8}-\d{6}-\d{3}\\resident$'){
        throw 'Unexpected replay scope'
    }
    $si.ArgumentList.Clear()
    $si.ArgumentList.Add('--local-profile')
    $si.ArgumentList.Add($saved.home)
    $si.RedirectStandardInput=$false
    [void]$si.Environment.Remove('DV_QA_AUDIO_RESIDENT_ROOT_V1')
} -Test {
    Set-LakeFront
    Assert-KeywordState 'moon' $saved.hash
    Invoke-LakeClick '设置'
    Invoke-LakeClick '播报规则'
    Invoke-LakeClick '关键词音效'
    [void](Find-LakeNode 'moon' Text)
    if((Find-LakeNode '移除素材' Button).Current.IsEnabled){throw 'File no longer bound after restart'}
    Save-LakePage reopened
}
