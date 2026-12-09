# Static positive and negative controls. Pass a known synthetic QA build and
# artifact pins from its independent evidence; no EXE or launcher is run.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$QaDirectory,
    [Parameter(Mandatory)][string]$ExpectedCommit,
    [Parameter(Mandatory)][string]$ExpectedExeSha256
)
$ErrorActionPreference = 'Stop'
$check = Join-Path $PSScriptRoot 'test-native-preview-command-contract.ps1'
$original = Join-Path $PSScriptRoot 'test-native-controller-receive-package.ps1'
$pins = @{ ExpectedMode = 'Receive'; ExpectedCommit = $ExpectedCommit; ExpectedExeSha256 = $ExpectedExeSha256 }
$ok = & $check -PackageDirectory $QaDirectory @pins
if (!$ok.passed -or $ok.verifiedCommands.Count -ne 4) { throw 'The known QA preview did not pass.' }
[pscustomobject]@{ fixture = 'untouched frozen package'; outcome = 'pass' }

$scratch = [IO.Directory]::CreateTempSubdirectory('DV-preview-command-qa-').FullName
$exeName = 'DanmakuVoice-native-preview.exe'
$binary = Join-Path $scratch $exeName
$metadata = Join-Path $scratch 'preview.json'
function Assert-Reject([string]$Label, [string]$Json, [string]$Reason) {
    [IO.File]::WriteAllText($metadata, $Json)
    try { $null = & $check -PackageDirectory $scratch @pins }
    catch {
        if (!$_.Exception.Message.Contains($Reason, [StringComparison]::Ordinal)) {
            throw "${Label}: wrong failure: $($_.Exception.Message)"
        }
        [pscustomobject]@{ fixture = $Label; outcome = 'rejected'; reason = $Reason }
        return
    }
    throw "${Label}: the inconsistent manifest was accepted."
}

try {
    [IO.File]::Copy((Join-Path $QaDirectory $exeName), $binary, $false)
    $originalJson = [IO.File]::ReadAllText((Join-Path $QaDirectory 'preview.json'))
    foreach ($case in @(
        @('offlineRun', "$exeName --offline-engine --tray"),
        @('qaCoreFlowRun', "$exeName --qa-controller-login"),
        @('qaControllerLoginRun', "$exeName --native-login-trial"),
        @('extraRun', "$exeName --settings"),
        @('kind', 'Synthetic fixture deliberately mislabeled as a Store release')
    )) {
        $key, $value = $case
        $clone = $originalJson | ConvertFrom-Json -AsHashtable
        $clone[$key] = $value
        $altered = ConvertTo-Json -InputObject $clone -Depth 5
        [IO.File]::WriteAllText($metadata, $altered)
        # Prove the precise gap in the PE/mode-only checker on real pinned bytes.
        $before = & $original -PackageDirectory $scratch -ExpectedMode Receive
        if (!$before.passed -or $before.sha256 -cne $ExpectedExeSha256) { throw "Red control did not reproduce: $key" }
        $reason = switch ($key) {
            extraRun { 'Unexpected or missing advertised preview commands.' }
            kind { 'Unexpected preview mode or distribution label.' }
            default { "Unexpected advertised preview command: $key." }
        }
        Assert-Reject $key $altered $reason
    }
    $duplicates = $originalJson.TrimEnd()
    $duplicates = $duplicates.Substring(0, $duplicates.Length - 1) + ',"offlineRun":"duplicate fixture"}'
    Assert-Reject 'duplicate JSON field' $duplicates 'Duplicate preview metadata field.'
} finally {
    [IO.File]::Delete($binary)
    [IO.File]::Delete($metadata)
    [IO.Directory]::Delete($scratch, $false)
}
