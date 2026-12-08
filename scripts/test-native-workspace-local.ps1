<#
.SYNOPSIS
Run the locked Windows workspace tests without hiding known fixture failures.
Each package runs even if an earlier package is red. This does not sign,
install, publish or modify Windows privileges.
#>
[CmdletBinding()]
param([Parameter(Mandatory)][string]$EvidenceDirectory)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if (!$IsWindows) { throw 'Run this Windows check in PowerShell 7 on Windows.' }
$envKeys = @('HTTP_PROXY','HTTPS_PROXY','ALL_PROXY','NO_PROXY')
$previous = @{}
$packages = @(
    'danmakuvoice-engine'
    'danmakuvoice-desktop-core'
    'danmakuvoice'
    'danmakuvoice-native-interaction'
    'danmaku-native-scene'
    'danmakuvoice-native'
)
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$absolute = [IO.Path]::GetFullPath($EvidenceDirectory)
if (Test-Path -LiteralPath $absolute) { throw 'Use a new directory for each test run.' }
[void][IO.Directory]::CreateDirectory($absolute)
$results = [ordered]@{}
Push-Location $root
try {
    foreach ($name in $envKeys) {
        $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
        $value = if ($name -eq 'NO_PROXY') { '127.0.0.1,localhost,::1' } else { 'http://127.0.0.1:1' }
        [Environment]::SetEnvironmentVariable($name, $value, 'Process')
    }
    $head = (& git rev-parse HEAD).Trim()
    if ($LASTEXITCODE) { throw 'Could not read commit.' }
    $trackedState = @(& git status --porcelain=v1 --untracked-files=normal)
    if ($LASTEXITCODE) { throw 'Could not read checkout status.' }
    $lines = @(& rustc -vV)
    if ($LASTEXITCODE) { throw 'Could not read Rust toolchain identity.' }
    foreach ($package in $packages) {
        Write-Output "Testing $package"
        $log = Join-Path $absolute "$package.log"
        & cargo test --locked --offline --no-fail-fast -p $package *> $log
        $results[$package] = $LASTEXITCODE
        Get-Content -LiteralPath $log | Select-String '^test result:|^error:'
    }
    [ordered]@{
        commit = $head
        working_tree_clean = $trackedState.Count -eq 0
        toolchain = $lines
        built_for = 'Windows'
        test_package_exit_codes = $results
        external_http = 'Process proxy hint only; not an OS firewall'
    } | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $absolute 'manifest.json') -Encoding utf8
} finally {
    foreach ($name in $previous.Keys) {
        [Environment]::SetEnvironmentVariable($name, $previous[$name], 'Process')
    }
    Pop-Location
}
if ($results.Values | Where-Object { $_ -ne 0 }) { exit 1 }
