#requires -Version 7.0
# Real Windows share violation, no desktop window or executable required.
param([Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
if(!$IsWindows){throw 'Windows file sharing modes required'}
$profileRoot=(New-Item -ItemType Directory -Path $OutputDirectory).FullName
$Mode='Bench'
$si=@{RedirectStandardInput=$true}
$p=@{StandardInput=[IO.StringWriter]::new();HasExited=$false}
$trace=[Collections.Generic.List[object]]::new()
function Assert-LakeHandle {}
function Write-LakeTrace($Kind,$Details) {
    if($Kind -ne 'reply-sharing'){throw 'Unexpected trace'}
    $trace.Add($Details)
    # Release the lock in direct response to observing contention. No timing race.
    $held.Dispose()
}
. "$PSScriptRoot\resident.ps1"
$file=Join-Path $profileRoot '1.json'
[IO.File]::WriteAllText($file,'{"id":1,"live":{"web":false,"device":false},"value":123}')
$held=[IO.File]::Open($file,'Open','ReadWrite','None')
try {
    try{[void][IO.File]::ReadAllText($file);throw 'Expected the original read to fail'}
    catch [IO.IOException] {
        if(($_.Exception.GetBaseException().HResult -band 65535) -ne 32){throw}
    }
    $answer=Send-ResidentCommand @{dump=$true}
} finally { $held.Dispose() }
if($answer.value -ne 123 -or $trace.Count -ne 1 -or $trace[0].code -ne 32 -or $trace[0].id -ne 1){
    throw 'Missing response or sharing trace'
}
$sent=$p.StandardInput.ToString().Trim().Split([char]10)
if($sent.Count -ne 1 -or ($sent[0]|ConvertFrom-Json).id -ne 1){throw 'Command resent'}
foreach($s in @('not-json','{"id":999}','{"id":4,"error":"denied"}','{"id":5,"live":{"web":true}}')){
    $next=$commandSequence.Value+1
    [IO.File]::WriteAllText((Join-Path $profileRoot "$next.json"),$s)
    $caught=$false
    try{[void](Send-ResidentCommand)}catch{
        if($_.Exception.Message.Contains('No readable response')){throw}
        $caught=$true
    }
    if(!$caught -or $trace.Count -ne 1){throw "Invalid reply accepted or retried at $next"}
}
$p.HasExited=$true
try {
    [void](Read-ResidentReply $file 1 ([Diagnostics.Stopwatch]::StartNew()))
    throw 'Stale file accepted'
} catch {if($_.Exception.Message -notlike 'No readable response*'){throw}}
'PASS: one request, one transient lock, matching response, four invalid replies and a stopped process.'
