#requires -Version 7.0
# Use only the engine lib test executable built with qa-fixtures.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
. "$PSScriptRoot\..\native-process-memory.ps1"
$dir=(New-Item -ItemType Directory -Path $OutputDirectory).FullName
$si=[Diagnostics.ProcessStartInfo]::new((Resolve-Path -LiteralPath $Exe).Path)
$si.UseShellExecute=$false
$si.RedirectStandardOutput=$si.RedirectStandardError=$si.RedirectStandardInput=$true
$si.CreateNoWindow=$true
$si.WorkingDirectory=$dir
$si.Environment['TEMP']=$si.Environment['TMP']=$si.Environment['LOCALAPPDATA']=$si.Environment['APPDATA']=$dir
$si.Environment['DV_ARCHIVE_SAMPLER']='true'
foreach($arg in '--exact','--ignored','--nocapture','--test-threads=1','live_history::tests::measure_live_archive'){
    $si.ArgumentList.Add($arg)
}
Get-FileHash -LiteralPath $si.FileName|ConvertTo-Json|Set-Content "$dir\binary.json"
$p=[Diagnostics.Process]::Start($si)
$errors=$p.StandardError.ReadToEndAsync()
$phases=[Collections.Generic.List[string]]::new()
try{
    $identity=$p.StartTime
    while($true){
        $read=$p.StandardOutput.ReadLineAsync()
        if(!$read.Wait(45000)){throw 'Timed out waiting for archive checkpoint'}
        $line=$read.Result
        if($null -eq $line){break}
        Add-Content "$dir\stdout.txt" $line
        if(!$line.StartsWith('DV_ARCHIVE ')){continue}
        $sample=$line.Substring(11)|ConvertFrom-Json -AsHashtable
        $phases.Add($sample.phase)
        $ws=Get-AuditPrivateWorkingSet -ProcessIds @($p.Id)
        $p.Refresh()
        if($p.HasExited -or $p.StartTime -ne $identity){throw 'Archive test process changed'}
        $sample.pid=$p.Id
        $sample.privateCommitBytes=$p.PrivateMemorySize64
        $sample.privateWorkingSetBytes=$ws[$p.Id]
        $sample.bufferBytes=[long]$sample.slot*$sample.capacity
        $sample|ConvertTo-Json -Compress|Add-Content "$dir\samples.jsonl"
        $p.StandardInput.WriteLine($sample.phase)
        $p.StandardInput.Flush()
    }
    if(!$p.WaitForExit(5000) -or $p.ExitCode -ne 0 -or ($phases -join ',') -cne 'empty,first,full,paged,rotated,switched'){
        throw 'Incomplete archive measurement'
    }
    Get-Content "$dir\samples.jsonl"|ConvertFrom-Json|Select-Object phase,messages,slot,capacity,bufferBytes,privateCommitBytes,privateWorkingSetBytes,elapsedUs
}finally{
    $p.StandardInput.Close()
    if(!$p.WaitForExit(5000)){$p.Kill();$p.WaitForExit()}
    $errors.Result|Set-Content "$dir\stderr.txt"
    $p.Dispose()
}
