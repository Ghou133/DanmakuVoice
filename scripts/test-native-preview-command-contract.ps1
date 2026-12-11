<#
.SYNOPSIS
Verifies every advertised *Run command in a pinned Windows preview manifest.
.DESCRIPTION
Checks ordinary, synthetic QA, sign-in trial and private receive manifests
against the exact commands emitted by build-native-preview.ps1. Reuses the
read-only PE/mode audit. This does not execute commands, inspect a live profile
or verify human instructions/runtime consent.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$PackageDirectory,
    [Parameter(Mandatory)][ValidateSet('Plain','Receive','Trial','PrivateReceive')][string]$ExpectedMode,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-f]{40}\z')][string]$ExpectedCommit,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-f]{64}\z')][string]$ExpectedExeSha256
)
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSVersion.Major -lt 7) { throw 'PowerShell 7 or later is required.' }

$exe = 'DanmakuVoice-native-preview.exe'
$kinds = @{
    Plain = 'Isolated development preview, not a Store release candidate or upgrade'
    Receive = 'Internal synthetic QA build, not a Store release candidate or upgrade'
    Trial = 'Opt-in local sign-in trial, not a Store release candidate or upgrade'
    PrivateReceive = 'Opt-in private room receive trial, not a Store release candidate or upgrade'
}
$commands = @{ offlineRun = "$exe --offline-engine" }
switch ($ExpectedMode) {
    Plain { $commands.Add('portableRun', $exe) }
    Receive {
        $commands.Add('qaCoreFlowRun', "$exe --qa-core-flow")
        $commands.Add('qaControllerLoginRun', "$exe --qa-controller-login")
        $commands.Add('qaControllerReceiveRun', "$exe --qa-controller-receive")
    }
    Trial { $commands.Add('nativeLoginTrialRun', "$exe --native-login-trial") }
    PrivateReceive { $commands.Add('nativeReceiveTrialRun', "$exe --native-receive-trial") }
}

$root = Get-Item -Force -LiteralPath $PackageDirectory
if ($root -isnot [IO.DirectoryInfo] -or $root.Attributes -band [IO.FileAttributes]::ReparsePoint) {
    throw 'Expected an ordinary preview directory.'
}
$manifest = Get-Item -Force -LiteralPath (Join-Path $root.FullName 'preview.json')
$binary = Get-Item -Force -LiteralPath (Join-Path $root.FullName $exe)
foreach ($file in @($manifest, $binary)) {
    if ($file -isnot [IO.FileInfo] -or $file.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw 'Expected ordinary preview manifest and executable files.'
    }
}
if ($manifest.Length -lt 1 -or $manifest.Length -gt 64KB) { throw 'Missing or oversized preview manifest.' }
$decoder = [Text.UTF8Encoding]::new($false, $true)
$manifestBytes = [IO.File]::ReadAllBytes($manifest.FullName)
if ($manifestBytes.Length -ne $manifest.Length) { throw 'Preview manifest changed during read.' }
$manifestHash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($manifestBytes)).ToLowerInvariant()
$manifestText = $decoder.GetString($manifestBytes).TrimStart([char]0xFEFF)
$document = [Text.Json.JsonDocument]::Parse($manifestText)
try {
    if ($document.RootElement.ValueKind -ne [Text.Json.JsonValueKind]::Object) {
        throw 'Expected a single preview metadata object.'
    }
    $fields = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    foreach ($entry in $document.RootElement.EnumerateObject()) {
        if (!$fields.Add($entry.Name)) { throw 'Duplicate preview metadata field.' }
    }
} finally { $document.Dispose() }
$stamp = $manifestText | ConvertFrom-Json -AsHashtable
if ($ExpectedMode -eq 'Plain') {
    if ($stamp.portableProfile -cne 'DanmakuVoice-native-internal' -or
        $stamp.offlineProfile -cne 'Offline\DanmakuVoice-native-internal') {throw 'Wrong portable profile layout.'}
    $launchers = @{
        normalLauncher = @('启动弹幕语音.cmd', 'start "" "%~dp0DanmakuVoice-native-preview.exe"')
        accountProfileLauncher = @('打开账号引导.cmd', 'start "" "%~dp0DanmakuVoice-native-preview.exe" --account-profile "%~dp0." --setup')
        localProfileLauncher = @('使用独立配置.cmd', 'if not exist "%~dp0Offline\" mkdir "%~dp0Offline" || exit /b 1', 'start "" "%~dp0DanmakuVoice-native-preview.exe" --local-profile "%~dp0Offline"')
    }
    foreach ($key in $launchers.Keys) {
        $name, $lines = $launchers[$key]
        if ($stamp[$key] -cne $name) { throw 'Wrong launcher name.' }
        $launcher = Get-Item -Force -LiteralPath (Join-Path $root.FullName $name)
        if ($launcher -isnot [IO.FileInfo] -or $launcher.Attributes -band [IO.FileAttributes]::ReparsePoint -or
            $launcher.Length -gt 1KB -or
            [IO.File]::ReadAllText($launcher.FullName,$decoder) -cne ((@('@echo off')+@($lines)+@('')) -join [Environment]::NewLine)) {
            throw "Wrong portable launcher $name"
        }
    }
}
if ($stamp -isnot [Collections.IDictionary] -or $stamp.kind -cne $kinds[$ExpectedMode] -or
    $stamp.distribution -cne 'Local development use only. License/source and Store gates audited separately.') {
    throw 'Unexpected preview mode or distribution label.'
}
# Match case and count in addition to checking values. Do not resolve or
# interpret shell syntax, file paths or options from the input JSON.
$runKeys = @($stamp.Keys | Where-Object { $_ -match 'Run\z' })
if ($runKeys.Count -ne $commands.Count) { throw 'Unexpected or missing advertised preview commands.' }
foreach ($name in $commands.Keys) {
    if ($runKeys -cnotcontains $name -or $stamp[$name] -isnot [string] -or $stamp[$name] -cne $commands[$name]) {
        throw "Unexpected advertised preview command: $name."
    }
}
if ($stamp.sourceCommit -cne $ExpectedCommit -or $stamp.sha256 -cne $ExpectedExeSha256) {
    throw 'Preview metadata does not match the external artifact pins.'
}
$verified = & (Join-Path $PSScriptRoot 'test-native-controller-receive-package.ps1') `
    -PackageDirectory $root.FullName -ExpectedMode $ExpectedMode
if (!$verified.passed -or $verified.sourceCommit -cne $ExpectedCommit -or $verified.sha256 -cne $ExpectedExeSha256) {
    throw 'Audited executable does not match the external artifact pins.'
}
if ((Get-FileHash -LiteralPath $manifest.FullName -Algorithm SHA256).Hash.ToLowerInvariant() -cne $manifestHash) {
    throw 'Preview manifest changed during static audit.'
}
[pscustomobject][ordered]@{
    passed = $true
    mode = $ExpectedMode
    sourceCommit = $verified.sourceCommit
    exeSha256 = $verified.sha256
    exeBytes = $verified.bytes
    manifestSha256 = $manifestHash
    verifiedCommands = @($commands.Keys | Sort-Object)
    directImports = $verified.directImports
    delayImports = $verified.delayImports
    evidenceBoundary = 'Static preview.json command/mode and PE identity; not execution, runtime consent or Store readiness.'
}
