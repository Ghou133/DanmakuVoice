#requires -Version 7.0
# Run the ordinary copy in separate disposable profiles. No real credentials,
# browser sign-in, device playback, OBS installation, streaming service or game.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [Parameter(Mandatory)][string]$Probe,
    [string[]]$Only
)
$ErrorActionPreference='Stop'
$imageAudit=Join-Path $PSScriptRoot 'image-evidence.ps1'
. $imageAudit
$exePath=(Get-Item -LiteralPath $Exe -ErrorAction Stop).FullName
$lib='danmakuvoice_doubao_auth_window.dll'
$dll=Join-Path (Split-Path -Parent $exePath) $lib
$probePath=(Get-Item -LiteralPath $Probe -ErrorAction Stop).FullName
$exeHash=(Get-FileHash -LiteralPath $exePath).Hash
$dllHash=(Get-FileHash -LiteralPath $dll).Hash
$root=[IO.Path]::GetFullPath($OutputDirectory)
if(Test-Path -LiteralPath $root){throw 'Use a fresh acceptance directory, preserving prior attempts'}
$cases=[ordered]@{}
function Add-WindowCase([string]$Key,[string]$Script,[string[]]$Options=@(),[string]$Mode='Direct') {
    $file=Join-Path $PSScriptRoot "test-$Script.ps1"
    if(!(Test-Path -LiteralPath $file -PathType Leaf)){throw "Missing $file"}
    if($cases.Contains($Key)){throw "Duplicate $Key"}
    $cases.Add($Key,[ordered]@{script=$file;options=$Options;mode=$Mode})
}
Add-WindowCase 'focus' 'focus'
Add-WindowCase 'focus-small' 'focus' @('-Narrow')
Add-WindowCase 'room-presentation' 'room-presentation' @('-Probe',$probePath)
Add-WindowCase 'room-presentation-small' 'room-presentation' @('-Narrow','-Probe',$probePath)
Add-WindowCase 'room-presentation-leave' 'room-presentation' @('-QuickLeave','-Probe',$probePath)
Add-WindowCase 'auth' 'auth' @('-Mode','Direct')
Add-WindowCase 'auth-account' 'auth' @('-Mode','Account') 'Account'
Add-WindowCase 'onboarding' 'onboarding'
Add-WindowCase 'onboarding-small' 'onboarding' @('-Width','780','-Height','580')
foreach($k in 'rules','gift-threshold','options','templates','draft-location','room-change',
    'readings','voices','service-options','layout','general','master-gain','load-failure','motion','visible-restore'){
    if($k -eq 'layout'){Add-WindowCase $k $k @('-Probe',$probePath)}
    else{Add-WindowCase $k $k}
}
Add-WindowCase 'services-en' 'service-options' @('-English')
Add-WindowCase 'clear-offline' 'general' @('-Mode','Offline') 'Offline'
foreach($mode in 'Direct','Account','Offline','Temporary'){
    Add-WindowCase "overlay-$mode" 'overlay' @('-Mode',$mode,'-Probe',$probePath) $mode
}
Add-WindowCase 'add-window' 'add-window' @('-Probe',$probePath)
Add-WindowCase 'add-window-small' 'add-window' @('-Narrow','-Probe',$probePath)
Add-WindowCase 'overlay-motion' 'overlay-motion' @('-Probe',$probePath)
foreach($lang in 'zh','en'){
    foreach($theme in 'night','mist'){
        foreach($width in 1040,780){
            $switches=@()
            if($lang -eq 'en'){$switches+='-English'}
            if($theme -eq 'mist'){$switches+='-Mist'}
            if($width -eq 780){$switches+='-Narrow'}
            Add-WindowCase "zip-$lang-$theme-$width" 'page-gallery' $switches
        }
    }
}
if($Only){
    foreach($name in $Only){if(!$cases.Contains($name)){throw "Unknown case $name"}}
    $selected=@($cases.Keys|Where-Object {$_ -in $Only})
}else{$selected=@($cases.Keys)}
$null=New-Item -ItemType Directory -Path $root
$runInfo=[ordered]@{
    started=[DateTime]::UtcNow;exe=$exePath;sha256=$exeHash;dll=$dllHash
    probe=(Get-FileHash -LiteralPath $probePath).Hash;selected=$selected;totalAvailable=$cases.Count
    imageAudit=(Get-FileHash -LiteralPath $imageAudit).Hash
    roomAudit=(Get-FileHash -LiteralPath "$PSScriptRoot\verify-room-presentation.py").Hash
    roomFixture=(Get-FileHash -LiteralPath "$PSScriptRoot\migration-fixture.ps1").Hash
    window=(Get-FileHash -LiteralPath "$PSScriptRoot\window.ps1").Hash
    drag=(Get-FileHash -LiteralPath "$PSScriptRoot\drag.ps1").Hash
    scripts=[ordered]@{}
}
foreach($name in $selected){$runInfo.scripts[$name]=(Get-FileHash -LiteralPath $cases[$name].script).Hash}
$runInfo | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath "$root\plan.json"
$results=@()
$hostPath=Join-Path $PSHOME 'pwsh.exe'
foreach($name in $selected){
    $case=$cases[$name]
    $folder=Join-Path $root $name
    $log=Join-Path $root "$name.log"
    $line=[ordered]@{
        name=$name;mode=$case.mode;start=[datetime]::UtcNow;ok=$false
        code=$null;failure=$null;windows=0;clicks=0;pages=0
        actionsOk=$false;images=0;frames=0;blank=@()
    }
    $cmdArgs=@('-NoLogo','-NoProfile','-NonInteractive','-File',$case.script,
               '-Exe',$exePath,'-OutputDirectory',$folder)+$case.options
    try {
        & $hostPath @cmdArgs *> $log
        $line.code=$LASTEXITCODE
        if($line.code -ne 0){throw "Exit $($line.code). See $name.log"}
        $meta=Get-Content -Raw -LiteralPath "$folder\lake-test.json"|ConvertFrom-Json
        if($meta.mode -cne $case.mode -or $meta.sha256 -ne $exeHash -or
           (Get-FileHash -LiteralPath "$folder\app\$lib").Hash -ne $dllHash){
            throw 'Mismatched portable copy or launch mode'
        }
        $runs=@(Get-ChildItem -LiteralPath $folder -Directory -Filter 'run-*')
        if(!$runs.Count){throw 'Missing window evidence'}
        foreach($run in $runs){
            $events=@(Get-Content -LiteralPath "$($run.FullName)\actions.jsonl" | ConvertFrom-Json)
            if($events[-1].kind -ne 'exit' -or $null -eq $events[-1].details -or $events[-1].details -ne 0 -or
                @($events|Where-Object kind -eq 'complete').Count -ne 1 -or
                @($events|Where-Object {$_.kind -in 'failed','forced-test-cleanup','failed-frame'}).Count){
                throw "Incomplete trace $($run.Name)"
            }
            $initial=@($events|Where-Object kind -eq 'initial')
            if($initial.Count -ne 1 -or $initial[0].details.modules.Count -or $initial[0].details.authWindow){
                throw 'Expected a native launch without the web host'
            }
            $line.windows++
            $line.clicks+=@($events|Where-Object kind -eq 'click').Count
            $line.pages+=@($events|Where-Object kind -eq 'page').Count
        }
        $line.actionsOk=$true
        foreach($run in $runs){
            $proof=Get-LakeImageEvidence $run.FullName
            $line.images+=$proof.images
            $line.frames+=$proof.frames
            foreach($blank in $proof.blank){$line.blank+="$($run.Name)/$blank"}
        }
        if($line.blank.Count){throw "Blank client capture in $name. See journal.jsonl for all affected frames."}
        $line.ok=$true
    }catch{
        $line.failure=$_.Exception.Message
    }
    $line.end=[datetime]::UtcNow
    $results+=$line
    $line|ConvertTo-Json -Depth 6 -Compress|Add-Content -LiteralPath "$root\journal.jsonl"
    Write-Output ("{0}/{1} {2} {3} {4}" -f $results.Count,$selected.Count,$name,$line.ok,$line.failure)
}
$bad=@($results|Where-Object {!$_.ok}|ForEach-Object name)
$summary=[ordered]@{
    total=$results.Count;failed=$bad;selected=$selected.Count;available=$cases.Count
    full=(!$bad.Count -and $results.Count -eq $cases.Count)
    cases=$results;ended=[DateTime]::UtcNow
}
$summary|ConvertTo-Json -Depth 7|Set-Content -LiteralPath "$root\result.json"
if($bad.Count){throw "Failed tests $($bad -join ', ')"}
