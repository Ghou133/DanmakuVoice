<#
.SYNOPSIS
Runs the static audit on four known-good staged packages and contradictory
fixtures. No executable is run. The supplied packages are read only.
.EXAMPLE
pwsh -NoProfile -File scripts/test-native-preview-mode-evidence.ps1 -PlainDirectory <plain> -QaReceiveDirectory <qa> -LoginTrialDirectory <login> -PrivateReceiveDirectory <private>

Use local staged x64 Release package directories containing preview.json and
DanmakuVoice-native-preview.exe. Keep the system temporary directory outside
the repository; synthetic copies are created there and removed in finally.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$PlainDirectory,
    [Parameter(Mandatory)][string]$QaReceiveDirectory,
    [Parameter(Mandatory)][string]$LoginTrialDirectory,
    [Parameter(Mandatory)][string]$PrivateReceiveDirectory
)
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSVersion.Major -lt 7) { throw 'PowerShell 7 or later is required.' }

$audit = Join-Path $PSScriptRoot 'test-native-controller-receive-package.ps1'
$exeName = 'DanmakuVoice-native-preview.exe'
$dirs = [ordered]@{
    Plain = $PlainDirectory
    Receive = $QaReceiveDirectory
    Trial = $LoginTrialDirectory
    PrivateReceive = $PrivateReceiveDirectory
}
$verified = @{}
foreach ($mode in $dirs.Keys) {
    $result = & $audit -PackageDirectory $dirs[$mode] -ExpectedMode $mode
    if (!$result.passed) { throw "Known-good $mode package did not pass the audit." }
    $verified[$mode] = $result
    [pscustomobject]@{ case = "Known-good $mode"; expected = 'pass'; evidence = $result.sha256 }
}

$repo = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$relativeTemp = [IO.Path]::GetRelativePath($repo, [IO.Path]::GetTempPath())
if (![IO.Path]::IsPathRooted($relativeTemp) -and $relativeTemp -notmatch '^\.\.(?:[/\\]|$)') {
    throw 'Set the system temporary directory outside the repository before running this test.'
}
$scratch = [IO.Directory]::CreateTempSubdirectory('DV-preview-mode-test-').FullName
$exe = Join-Path $scratch $exeName
$manifest = Join-Path $scratch 'preview.json'

function Test-Rejection {
    param($Case, $Mode, $ImageMode, $Reason, [string]$AppendMarker, [switch]$AddQaMetadata)
    $metadata = Get-Content -LiteralPath (Join-Path $dirs[$Mode] 'preview.json') -Raw | ConvertFrom-Json -AsHashtable
    $metadata.sourceCommit = $verified[$ImageMode].sourceCommit
    if ($AddQaMetadata) { $metadata['qaCoreFlowRun'] = "$exeName --qa-core-flow" }
    $target = [IO.File]::Create($exe)
    try {
        $source = [IO.File]::OpenRead((Join-Path $dirs[$ImageMode] $exeName))
        try { $source.CopyTo($target) } finally { $source.Dispose() }
        if ($AppendMarker) { $target.Write([Text.Encoding]::ASCII.GetBytes($AppendMarker)) }
    } finally {
        $target.Dispose()
    }
    $metadata.bytes = (Get-Item -LiteralPath $exe).Length
    $metadata.sha256 = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
    $metadata | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $manifest -Encoding utf8

    try {
        $null = & $audit -PackageDirectory $scratch -ExpectedMode $Mode
    } catch {
        if (!$_.Exception.Message.Contains($Reason, [StringComparison]::Ordinal)) {
            throw "${Case}: wrong failure: $($_.Exception.Message)"
        }
        [pscustomobject]@{ case = $Case; expected = 'reject'; evidence = $_.Exception.Message }
        return
    }
    throw "${Case}: the contradictory package was accepted."
}

try {
    $privateMarker = '--native-receive-trial is a separate private room receive mode'
    $privateError = 'Only PrivateReceive mode may contain the native room receive trial parser marker.'
    Test-Rejection 'Plain with QA image' Plain Receive 'QA flag marker is not allowed in Plain mode: --qa-controller-receive'
    Test-Rejection 'Plain with private receive image' Plain PrivateReceive $privateError
    Test-Rejection 'Plain with login trial image' Plain Trial 'Ordinary preview must not contain the native sign-in trial parser marker.'
    Test-Rejection 'Plain with a QA editor marker' Plain Plain 'QA flag marker is not allowed in Plain mode: --voice-editor-fixture' -AppendMarker '--voice-editor-fixture'
    Test-Rejection 'Plain with extra QA metadata' Plain Plain 'Ordinary preview must not advertise QA features or commands.' -AddQaMetadata
    Test-Rejection 'Login trial with private receive image' Trial PrivateReceive $privateError
    Test-Rejection 'Login trial with only a parser message' Trial Plain 'Expected the native sign-in trial implementation marker in the image.' -AppendMarker '--native-login-trial is a separate temporary sign-in mode'
    Test-Rejection 'QA receive with a private marker' Receive Receive $privateError -AppendMarker $privateMarker
    Test-Rejection 'QA receive with the login implementation marker' Receive Receive 'Native sign-in trial implementation marker is not allowed in Receive mode.' -AppendMarker 'danmakuvoice-native-login-trial-'
    Test-Rejection 'Private receive with a QA marker' PrivateReceive PrivateReceive 'QA flag marker is not allowed in PrivateReceive mode: --synthetic-feed' -AppendMarker '--synthetic-feed'
} finally {
    [IO.File]::Delete($exe)
    [IO.File]::Delete($manifest)
    [IO.Directory]::Delete($scratch, $false)
}
