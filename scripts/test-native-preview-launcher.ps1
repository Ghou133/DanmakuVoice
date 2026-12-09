<#
.SYNOPSIS
Statically verify an unpacked, four-file double-click preview handoff.
.DESCRIPTION
Use commit and EXE SHA-256 pins from the independent release record, NOT from
the adjacent preview.json. Plain previews, MSIX and source distributions have
different layouts; this check applies only to the three named launcher modes.
No files are written. Neither the launcher nor the app is executed.
.EXAMPLE
./scripts/test-native-preview-launcher.ps1 -PackageDirectory $stage -ExpectedMode PrivateReceive -ExpectedCommit $commit -ExpectedSha256 $sha
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$PackageDirectory,
    [Parameter(Mandatory)][ValidateSet('Receive','Trial','PrivateReceive')][string]$ExpectedMode,
    [Parameter(Mandatory)][ValidatePattern('\A(?:[a-f0-9]{40}|[a-f0-9]{64})\z')][string]$ExpectedCommit,
    [Parameter(Mandatory)][ValidatePattern('\A[a-f0-9]{64}\z')][string]$ExpectedSha256
)
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSVersion.Major -lt 7) { throw 'PowerShell 7 or later is required.' }

$contract = @{
    Receive        = @('开始接收测试.cmd', '--qa-controller-receive')
    Trial          = @('本人扫码试用.cmd', '--native-login-trial')
    PrivateReceive = @('本人接收试用.cmd', '--native-receive-trial')
}
$name, $flag = $contract[$ExpectedMode]
$exeName = 'DanmakuVoice-native-preview.exe'
$guideName = '测试说明.txt'
$allowed = [Collections.Generic.HashSet[string]]::new(
    [string[]]@($name, $guideName, $exeName, 'preview.json'), [StringComparer]::Ordinal)
$directory = Get-Item -LiteralPath $PackageDirectory -Force
if ($directory -isnot [IO.DirectoryInfo] -or $directory.Attributes -band [IO.FileAttributes]::ReparsePoint) {
    throw 'Expected an ordinary package directory.'
}
$entries = @(Get-ChildItem -LiteralPath $directory.FullName -Force)
if ($entries.Count -ne $allowed.Count) { throw 'Expected exactly the four handoff files.' }
foreach ($entry in $entries) {
    if ($entry -isnot [IO.FileInfo] -or $entry.Attributes -band [IO.FileAttributes]::ReparsePoint -or
        !$allowed.Contains($entry.Name)) { throw 'Unexpected name or non-regular package entry.' }
}

$launcher = Get-Item -LiteralPath (Join-Path $directory.FullName $name)
if ($launcher.Length -gt 256) { throw 'Unexpected launcher contents or arguments.' }
$launcherText = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($launcher.FullName))
# Only these two ASCII lines are allowed. Older handoffs have LF on line 1,
# CRLF on line 2. Never interpret the contents using cmd or Invoke-Expression.
$expectedText = "@echo off`n" + '"%~dp0' + $exeName + '" ' + $flag + "`n"
if (!$launcherText.Replace("`r`n", "`n").Equals($expectedText, [StringComparison]::Ordinal)) {
    throw 'Unexpected launcher contents or arguments.'
}

$guide = Get-Item -LiteralPath (Join-Path $directory.FullName $guideName)
if ($guide.Length -lt 1 -or $guide.Length -gt 64KB) { throw 'Missing or oversized handoff guide.' }
$utf8 = [Text.UTF8Encoding]::new($false, $true)
$guideText = $utf8.GetString([IO.File]::ReadAllBytes($guide.FullName)).TrimStart([char]0xFEFF)
$sourceLines = @($guideText -split '\r?\n' | Where-Object { $_ -match '^\s*来源(?:提交)?\s*[:：]' })
$sourceValue = '^(?:来源|来源提交)：' + [regex]::Escape($ExpectedCommit.ToLowerInvariant()) + '\z'
if ($sourceLines.Count -ne 1 -or $sourceLines[0] -cnotmatch $sourceValue) {
    throw 'Guide must contain one source line matching the pinned commit.'
}
if (!$guideText.Contains($name, [StringComparison]::Ordinal)) { throw 'Guide does not name the expected launcher.' }
foreach ($other in $contract.Values) {
    if ($other[0] -cne $name -and $guideText.Contains($other[0], [StringComparison]::Ordinal)) {
        throw 'Guide names a different launcher.'
    }
}

# Reuse the PE/mode audit; it verifies the manifest's hash against the actual
# binary, but cannot by itself distinguish two otherwise-valid revisions.
$audit = & (Join-Path $PSScriptRoot 'test-native-controller-receive-package.ps1') `
    -PackageDirectory $directory.FullName -ExpectedMode $ExpectedMode
if (!$audit.passed -or $audit.sourceCommit -cne $ExpectedCommit.ToLowerInvariant() -or
    $audit.sha256 -cne $ExpectedSha256.ToLowerInvariant()) { throw 'Audited package does not match the external pins.' }
[pscustomobject][ordered]@{
    passed = $true
    mode = $audit.expectedMode
    sourceCommit = $audit.sourceCommit
    exeSha256 = $audit.sha256
    launcher = $name
    argument = $flag
    evidenceBoundary = 'Static four-file handoff, pinned binary, declared source and exact launcher; not a reproducible-build proof, instruction review or runtime test.'
}
