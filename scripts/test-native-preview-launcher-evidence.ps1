<#
.SYNOPSIS
Exercise the double-click handoff audit on an unmodified local PrivateReceive
package and intentionally mismatched copies. Never execute the package.
.EXAMPLE
./scripts/test-native-preview-launcher-evidence.ps1 -PackageDirectory $stage -ExpectedCommit $commit -ExpectedSha256 $sha
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$PackageDirectory,
    [Parameter(Mandatory)][string]$ExpectedCommit,
    [Parameter(Mandatory)][string]$ExpectedSha256
)
$ErrorActionPreference = 'Stop'
$check = Join-Path $PSScriptRoot 'test-native-preview-launcher.ps1'
$pins = @{ ExpectedMode = 'PrivateReceive'; ExpectedCommit = $ExpectedCommit; ExpectedSha256 = $ExpectedSha256 }
$known = & $check -PackageDirectory $PackageDirectory @pins
if (!$known.passed) { throw 'Expected a known-good input.' }
[pscustomobject]@{ case = 'untouched package'; expected = 'pass'; evidence = $known.exeSha256 }

function Assert-Rejected([string]$Label, [string]$Reason, [hashtable]$CasePins = $pins) {
    try { $null = & $check -PackageDirectory $scratch @CasePins }
    catch {
        if (!$_.Exception.Message.Contains($Reason, [StringComparison]::Ordinal)) {
            throw "${Label}: wrong failure: $($_.Exception.Message)"
        }
        [pscustomobject]@{ case = $Label; expected = 'reject'; evidence = $Reason }
        return
    }
    throw "${Label}: audit accepted the mismatch."
}

$scratch = [IO.Directory]::CreateTempSubdirectory('DV-handoff-fixture-').FullName
$guide = Join-Path $scratch '测试说明.txt'
$cmd = Join-Path $scratch $known.launcher
$manifest = Join-Path $scratch 'preview.json'
$extra = Join-Path $scratch 'alternative.cmd'
$exeName = 'DanmakuVoice-native-preview.exe'
$fileNames = @($known.launcher, '测试说明.txt', 'preview.json', $exeName)
try {
    foreach ($name in $fileNames) {
        [IO.File]::Copy((Join-Path $PackageDirectory $name), (Join-Path $scratch $name), $false)
    }
    $cmdText = [IO.File]::ReadAllText($cmd)
    $commandCases = [ordered]@{
        'wrong mode' = $cmdText.Replace('--native-receive-trial', '--qa-controller-receive')
        'bare EXE lookup' = $cmdText.Replace('%~dp0', '')
        'trailing line' = $cmdText + "rem stale`r`n"
        'ignored-looking control byte' = $cmdText.Insert(1, [char]0)
    }
    foreach ($case in $commandCases.Keys) {
        [IO.File]::WriteAllText($cmd, $commandCases[$case])
        Assert-Rejected $case 'Unexpected launcher contents or arguments.'
    }
    [IO.File]::Copy((Join-Path $PackageDirectory $known.launcher), $cmd, $true)

    $guideText = [IO.File]::ReadAllText($guide)
    $otherCommit = if ($known.sourceCommit.StartsWith('0')) { '1' } else { '0' }
    $otherCommit += $known.sourceCommit.Substring(1)
    [IO.File]::WriteAllText($guide, $guideText.Replace($known.sourceCommit, $otherCommit))
    Assert-Rejected 'guide from different source' 'Guide must contain one source line matching the pinned commit.'
    [IO.File]::WriteAllText($guide, $guideText + "`n来源提交：$otherCommit`n")
    Assert-Rejected 'duplicate source declarations' 'Guide must contain one source line matching the pinned commit.'
    [IO.File]::WriteAllText($guide, $guideText.Replace($known.launcher, 'unknown.cmd'))
    Assert-Rejected 'guide omits correct launcher' 'Guide does not name the expected launcher.'
    [IO.File]::WriteAllText($guide, $guideText + "`n本人扫码试用.cmd`n")
    Assert-Rejected 'guide names another known mode' 'Guide names a different launcher.'
    [IO.File]::Copy((Join-Path $PackageDirectory '测试说明.txt'), $guide, $true)

    [IO.File]::WriteAllText($extra, '')
    Assert-Rejected 'extra local entrypoint' 'Expected exactly the four handoff files.'
    [IO.File]::Delete($extra)
    $otherHash = if ($known.exeSha256.StartsWith('0')) { '1' } else { '0' }
    $badPins = $pins.Clone()
    $badPins.ExpectedSha256 = $otherHash + $known.exeSha256.Substring(1)
    Assert-Rejected 'wrong independent hash pin' 'Audited package does not match the external pins.' $badPins
    $info = [IO.File]::ReadAllText($manifest) | ConvertFrom-Json -AsHashtable
    $info.sourceCommit = $otherCommit
    [IO.File]::WriteAllText($manifest, ($info | ConvertTo-Json -Depth 6))
    Assert-Rejected 'manifest relabels original bytes' 'Audited package does not match the external pins.'
} finally {
    foreach ($name in $fileNames) { [IO.File]::Delete((Join-Path $scratch $name)) }
    [IO.File]::Delete($extra)
    [IO.Directory]::Delete($scratch, $false)
}
