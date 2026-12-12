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
$envKeys = @('HTTP_PROXY','HTTPS_PROXY','ALL_PROXY','NO_PROXY','DANMAKUVOICE_TEST_FFMPEG','DANMAKUVOICE_TEST_ISOLATE_HOST','TEMP','TMP')
$previous = @{}
$packages = @(
    'danmakuvoice-engine'
    'danmakuvoice-desktop-core'
    'danmakuvoice'
    'danmakuvoice-doubao-auth-window'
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
    $head = (& git rev-parse --verify HEAD).Trim()
    if ($LASTEXITCODE -ne 0 -or $head -notmatch '^[0-9a-f]{40,64}$') { throw 'Could not read commit.' }
    if (@(& git status --porcelain=v1 --untracked-files=normal).Count -or $LASTEXITCODE) {
        throw 'Test a frozen, clean local worktree.'
    }
    $lock = (Get-FileHash -LiteralPath 'Cargo.lock' -Algorithm SHA256).Hash
    $ffmpeg = Join-Path $root 'crates/desktop/embedded/ffmpeg.exe'
    $ffmpegHash = (Get-FileHash -LiteralPath $ffmpeg -Algorithm SHA256).Hash
    if ($ffmpegHash -ne '8FB7ECC11F4F7A441AE7075A81C984289250B166E78DEDF51900BBEB1A96EF4D') {
        throw 'Tracked FFmpeg fixture SHA-256 is unexpected.'
    }
    $scratch = Join-Path $absolute 'temp'
    [void][IO.Directory]::CreateDirectory($scratch)
    foreach ($name in $envKeys) {
        $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
        $value = switch ($name) {
            'NO_PROXY' { '127.0.0.1,localhost,::1' }
            'DANMAKUVOICE_TEST_FFMPEG' { $ffmpeg }
            'DANMAKUVOICE_TEST_ISOLATE_HOST' { '1' }
            'TEMP' { $scratch }
            'TMP' { $scratch }
            default { 'http://127.0.0.1:1' }
        }
        [Environment]::SetEnvironmentVariable($name, $value, 'Process')
    }
    $lines = @(& rustc -vV)
    if ($LASTEXITCODE) { throw 'Could not read Rust toolchain identity.' }
    foreach ($package in $packages) {
        Write-Output "Testing $package"
        $log = Join-Path $absolute "$package.log"
        & cargo test --locked --offline --no-fail-fast -p $package *> $log
        $results[$package] = $LASTEXITCODE
        Get-Content -LiteralPath $log | Select-String '^test result:|^error:'
    }
    $endHead = (& git rev-parse --verify HEAD).Trim()
    if ($LASTEXITCODE -ne 0) { throw 'Could not read final commit.' }
    $endStatus = @(& git status --porcelain=v1 --untracked-files=normal)
    if ($LASTEXITCODE -ne 0) { throw 'Could not read final worktree status.' }
    $unchanged = $head -ceq $endHead -and $endStatus.Count -eq 0 -and
        $lock -ceq (Get-FileHash -LiteralPath 'Cargo.lock' -Algorithm SHA256).Hash
    [ordered]@{
        commit = $head
        working_tree_unchanged = $unchanged
        cargo_lock_sha256 = $lock
        ffmpeg_sha256 = $ffmpegHash
        run_kind = 'Independent per-package tests (not feature-unified --workspace)'
        toolchain = $lines
        built_for = 'Windows'
        test_package_exit_codes = $results
        controller_unit_host = 'No audio or OBS discovery or application startup read. Named output fails against an empty inventory. Unexpected default output and startup writes panic.'
        external_http = 'Process proxy hint only; not an OS firewall'
    } | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $absolute 'manifest.json') -Encoding utf8
    if (!$unchanged) { throw 'Commit, lock or worktree changed during tests; results cannot validate that snapshot.' }
} finally {
    foreach ($name in $previous.Keys) {
        if ($null -eq $previous[$name]) { Remove-Item -LiteralPath "Env:$name" -ErrorAction SilentlyContinue }
        else { [Environment]::SetEnvironmentVariable($name, $previous[$name], 'Process') }
    }
    Pop-Location
}
if ($results.Values | Where-Object { $_ -ne 0 }) { exit 1 }
