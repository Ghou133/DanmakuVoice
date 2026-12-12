#requires -Version 7.0
# Only saves local connection settings to the fresh copy. No picker, login,
# health probe, service launch, microphone, playback or real reference file.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,[switch]$English)
$ErrorActionPreference='Stop'
$size=if($English){@{Width=780;Height=580}}else{@{Width=1040;Height=740}}
& "$PSScriptRoot\window.ps1" -Mode Direct -Exe $Exe -Visible -OutputDirectory $OutputDirectory @size -Test {
    function Get-VoiceLabel([string]$Zh,[string]$En){if($English){$En}else{$Zh}}
    $name=Get-VoiceLabel '名字' 'Name'
    $keep=Get-VoiceLabel '继续编辑' 'Keep editing'
    $back=Get-VoiceLabel '返回设置' 'Back to settings'
    $close=Get-VoiceLabel '关闭设置' 'Close settings'
    $create=Get-VoiceLabel '添加 dots.tts 音色' 'Add dots.tts voice'
    function Assert-VoiceDraft([string]$Expected) {
        $fields=@(Get-LakeEntries|Where-Object {$_.name -ceq $name -and $_.kind -eq 'Edit'})
        if($fields.Count -ne 1 -or $fields[0].value -cne $Expected){throw "Incorrect voice draft. Expected '$Expected'."}
    }
    function Assert-VoiceReview {
        $button=Find-LakeNode $keep Button
        if(!$button.Current.HasKeyboardFocus){throw 'Keyboard focus must begin on Keep editing'}
        if(Get-LakeEntries|Where-Object {$_.kind -eq 'Edit'}){throw 'Draft should not appear behind the question'}
    }
    function Get-ServiceBaseline([string]$Label){
        $rows=@(Get-LakeEntries|Where-Object {$_.name -ceq $Label -and !$_.off})
        if($rows.Count -ne 1){throw "Expected one visible title for $Label"}
        $rows[0].box[1]
    }
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开'
    Invoke-LakeClick '设置'
    if($English){
        Invoke-LakeClick '通用'
        Invoke-LakeClick '晨雾' RadioButton -Delay 1100
        Invoke-LakeClick 'English'
        Invoke-LakeClick $back
    }
    Invoke-LakeClick (Get-VoiceLabel '声音' 'Voices')
    Invoke-LakeClick (Get-VoiceLabel '选择声音服务' 'Choose a service')
    Save-LakePage doubao
    $titles=@((Get-ServiceBaseline (Get-VoiceLabel '连接豆包' 'Connect to Doubao')))
    Invoke-LakeClick 'Fish Audio'
    Save-LakePage fish
    $titles+=Get-ServiceBaseline (Get-VoiceLabel '连接 Fish Audio' 'Connect to Fish Audio')
    Invoke-LakeClick 'GPT-SoVITS'
    Save-LakePage gpt-before
    $titles+=Get-ServiceBaseline (Get-VoiceLabel '连接 GPT-SoVITS' 'Connect to GPT-SoVITS')
    Invoke-LakeClick (Get-VoiceLabel '添加 GPT-SoVITS 连接' 'Add GPT-SoVITS connection') -Delay 760
    [void](Find-LakeNode (Get-VoiceLabel '选择 GPT-SoVITS 目录' 'Choose GPT-SoVITS folder') Button)
    Save-LakePage gpt
    $titles+=Get-ServiceBaseline (Get-VoiceLabel '选择模型和参考录音' 'Model and reference audio')
    Invoke-LakeClick 'dots.tts'
    Save-LakePage local-before
    $titles+=Get-ServiceBaseline (Get-VoiceLabel '连接 dots.tts' 'Connect to dots.tts')
    Invoke-LakeClick (Get-VoiceLabel '添加 dots.tts 连接' 'Add dots.tts connection') -Delay 760
    Save-LakePage local
    $titles+=Get-ServiceBaseline (Get-VoiceLabel '用录音制作声音' 'Voice from a recording')
    Write-LakeTrace 'service-title-top' $titles
    $positions=$titles|Measure-Object -Minimum -Maximum
    if($positions.Maximum - $positions.Minimum -gt 2){throw "Service headings jump across tabs or save: $titles"}
    $check=Find-LakeNode (Get-VoiceLabel '检查' 'Check') Button
    $start=Find-LakeNode (Get-VoiceLabel '启动' 'Start') Button
    $stop=Find-LakeNode (Get-VoiceLabel '停止' 'Stop') Button
    if(!$check.Current.IsEnabled -or !$start.Current.IsEnabled -or $stop.Current.IsEnabled){throw 'Invalid ownership state'}
    $cx=$check.Current.BoundingRectangle
    $sx=$start.Current.BoundingRectangle
    $tx=$stop.Current.BoundingRectangle
    if($cx.Right -gt $sx.Left -or $sx.Right -gt $tx.Left -or ($tx.Bottom-$cx.Top) -gt $cx.Height+2){throw 'Overlapping or misaligned service commands'}
    Invoke-LakeClick $create
    Invoke-LakeClick $name Edit
    Send-LakeKey 65
    Send-LakeKey 66
    Assert-VoiceDraft 'ab'
    Save-LakePage typed
    Invoke-LakeClick (Get-VoiceLabel '连接设置' 'Connection settings')
    Assert-VoiceReview
    Save-LakePage leaving
    Invoke-LakeClick $keep -Fraction 0.09
    Assert-VoiceDraft 'ab'
    Save-LakePage kept
    Invoke-LakeClick $close
    Assert-VoiceReview
    Send-LakeKey 27 520
    Assert-VoiceDraft 'ab'
    Invoke-LakeClick $back
    Assert-VoiceReview
    Invoke-LakeClick (Get-VoiceLabel '放弃草稿并返回' 'Discard draft and return') -Fraction 0.84
    Invoke-LakeClick $create
    Assert-VoiceDraft ''
    if((Find-LakeNode (Get-VoiceLabel '添加音色' 'Add voice') Button).Current.IsEnabled){throw 'Adding a voice without audio must be disabled'}
    Save-LakePage reopened
    python -c "import sqlite3,sys,pathlib
with sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True) as c:
    providers=[row[0] for row in c.execute('select provider from connections order by provider')]
    if providers!=['dots','gpt_sovits'] or c.execute('select count(*) from presets').fetchone()!=(0,): raise ValueError('Saving a connection must not save the draft')
" $database
    if($LASTEXITCODE){throw 'Edited service data crossed scope'}
}
