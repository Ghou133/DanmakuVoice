#requires -Version 7.0
# Scoped engineering checks, not a workspace or real-device acceptance run.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$OutputDirectory,
    [ValidateNotNullOrEmpty()]
    [ValidateSet('native-mixed','scene','engine-live','engine-transport','engine-audio','engine-ffmpeg','engine-history','desktop-history','desktop-rules','desktop-sounds','engine-sounds')]
    [string[]]$Suite = @('native-mixed','scene','engine-live','engine-transport','engine-audio','engine-ffmpeg','engine-history','desktop-history','desktop-rules','desktop-sounds','engine-sounds')
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if (-not $Suite -or $Suite.Count -eq 0) { throw 'Choose at least one known test suite.' }
if (-not $IsWindows) { throw 'Use Windows PowerShell 7 on the test host.' }
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$outputPath = [IO.Path]::GetFullPath($OutputDirectory, (Get-Location).ProviderPath)
if (Test-Path -LiteralPath $outputPath) { throw 'Choose a new evidence directory.' }
$cargoExe = (Get-Command cargo -CommandType Application | Select-Object -First 1).Source
if (-not $cargoExe) { throw 'Cargo is unavailable.' }
$matrix = @{
    'native-mixed' = @('-p', 'danmakuvoice-native', '--features', 'qa-fixtures,native-receive-trial')
    'scene' = @('-p', 'danmaku-native-scene')
    'engine-live' = @('-p', 'danmakuvoice-engine', '--features', 'qa-fixtures', '--lib', 'live::')
    # Only the paused-clock, in-memory duplex fixtures, never a real endpoint.
    'engine-transport' = @('-p', 'danmakuvoice-engine', '--lib', 'bilibili::tests::stalled_room_', '--', '--test-threads=1')
    'engine-audio' = @('-p', 'danmakuvoice-engine', '--lib', 'audio::')
    'engine-ffmpeg' = @('-p', 'danmakuvoice-engine', '--lib', 'ffmpeg::')
    'engine-history' = @('-p', 'danmakuvoice-engine', '--lib', 'live_history::')
    # Desktop controller epoch checks use temporary isolated profiles only.
    'desktop-history' = @('-p', 'danmakuvoice-desktop-core', '--lib', 'app::history_epoch_tests::', '--', '--test-threads=1')
    'desktop-rules' = @('-p', 'danmakuvoice-desktop-core', '--lib', 'preview_rule_toggles::')
    'desktop-sounds' = @('-p', 'danmakuvoice-desktop-core', '--lib', 'app::preview_sounds::')
    'engine-sounds' = @('-p', 'danmakuvoice-engine', '--lib', '--', '--test-threads=1',
        'playback::tests::clip_only_message_plays_without_a_tts_connection',
        'playback::tests::managed_sound_plans_decode_their_frozen_pcm_after_replacement_and_removal')
}
$requiredFixtures = @{
    'engine-transport' = @(
        'bilibili::tests::stalled_room_auth_write_is_a_transport_failure_not_a_credential_rejection'
        'bilibili::tests::stalled_room_writes_fail_as_reconnectable_stream_errors'
        'bilibili::tests::stalled_room_writes_yield_immediately_to_stop_and_receiver_close'
    )
    'desktop-history' = @(
        'app::history_epoch_tests::retired_controller_archive_handle_survives_same_room_account_epoch_replacement'
        'app::history_epoch_tests::same_archive_requires_current_session_but_same_room_restart_keeps_it'
    )
    'engine-sounds' = @(
        'playback::tests::clip_only_message_plays_without_a_tts_connection'
        'playback::tests::managed_sound_plans_decode_their_frozen_pcm_after_replacement_and_removal'
    )
}
function Get-CleanRevision {
    $status = @(git -C $root status --porcelain=v1 --untracked-files=normal)
    if ($LASTEXITCODE -ne 0 -or $status.Count -gt 0) {
        throw 'Use a clean local checkout or isolated worktree.'
    }
    $id = git -C $root rev-parse --verify HEAD
    if ($LASTEXITCODE -ne 0 -or $id -notmatch '^[0-9a-f]{40}$') { throw 'Source revision could not be verified.' }
    $id
}
$commit = Get-CleanRevision
$ffmpeg = $null
$ffmpegHash = $null
if ($Suite -contains 'engine-ffmpeg' -or $Suite -contains 'engine-sounds') {
    $ffmpeg = Join-Path $root 'crates/desktop/embedded/ffmpeg.exe'
    $ffmpegHash = (Get-FileHash -LiteralPath $ffmpeg -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($ffmpegHash -cne '8fb7ecc11f4f7a441ae7075a81c984289250b166e78dedf51900bbeb1a96ef4d') {
        throw 'The bundled FFmpeg fixture does not match the pinned Windows decoder.'
    }
}
$rust = rustc --version
if ($LASTEXITCODE -ne 0) { throw 'Rust toolchain could not be verified.' }
# Require an evidence folder outside the source tree unless it is inside its ignored target directory.
$relative = [IO.Path]::GetRelativePath($root, $outputPath)
if (-not [IO.Path]::IsPathRooted($relative) -and $relative -notmatch '^\.\.(\\|$)' -and $relative -notmatch '^target\\') {
    throw 'Keep the evidence outside the worktree or under its ignored target directory.'
}
New-Item -ItemType Directory -Path $outputPath | Out-Null
$reportPath = Join-Path $outputPath 'result.json'
$report = [ordered]@{
    source = $commit; rust = $rust; ffmpegSha256 = $ffmpegHash; scope = 'offline synthetic Windows tests, not full workspace or real hardware'
    startedUtc = [DateTime]::UtcNow.ToString('o'); completedUtc = $null
    sourceUnchanged = $false; verdict = 'incomplete'; suites = @()
}
function Write-Report {
    $report | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $reportPath -Encoding utf8NoBOM
}
Write-Report
$oldEnv = @{}
foreach ($key in 'TEMP', 'TMP', 'CARGO_NET_OFFLINE', 'DANMAKUVOICE_TEST_FFMPEG',
        'DANMAKUVOICE_DECODER_EXIT_PROBE', 'DANMAKUVOICE_CONSOLE_PROBE_CHILD') {
    $oldEnv[$key] = [Environment]::GetEnvironmentVariable($key, 'Process')
}
Push-Location -LiteralPath $root
try {
    $env:CARGO_NET_OFFLINE = 'true'
    if ($null -eq $ffmpeg) {
        Remove-Item Env:DANMAKUVOICE_TEST_FFMPEG -ErrorAction SilentlyContinue
    } else {
        $env:DANMAKUVOICE_TEST_FFMPEG = $ffmpeg
    }
    Remove-Item -Path Env:DANMAKUVOICE_DECODER_EXIT_PROBE, Env:DANMAKUVOICE_CONSOLE_PROBE_CHILD -ErrorAction SilentlyContinue
    foreach ($name in ($Suite | Select-Object -Unique)) {
        $scratch = Join-Path $outputPath "temp-$name"
        New-Item -ItemType Directory -Path $scratch | Out-Null
        $env:TEMP = $env:TMP = $scratch
        $log = Join-Path $outputPath "$name.log"
        # An immediately blocked or silent child still gets an empty log and
        # a recorded non-pass, rather than an error while parsing evidence.
        New-Item -ItemType File -Path $log | Out-Null
        $argsForSuite = $matrix[$name]
        & $cargoExe test --locked --offline @argsForSuite 2>&1 | ForEach-Object { $_.ToString() } |
            Tee-Object -FilePath $log
        $testExit = $LASTEXITCODE
        $summaries = @(Select-String -LiteralPath $log -Pattern '^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;')
        $passCount = 0; $failCount = 0; $ignoreCount = 0
        foreach ($summary in $summaries) {
            $groups = $summary.Matches[0].Groups
            $passCount += [int]$groups[2].Value
            $failCount += [int]$groups[3].Value
            $ignoreCount += [int]$groups[4].Value
        }
        $left = @(Get-ChildItem -Force -LiteralPath $scratch).Count
        $suiteReport = [ordered]@{
            name = $name; args = $argsForSuite; exit = $testExit; confirmedPass = $passCount
            confirmedFail = $failCount; ignored = $ignoreCount; tempEntriesRemaining = $left
            passed = ($testExit -eq 0 -and $passCount -gt 0 -and $failCount -eq 0 -and $left -eq 0)
        }
        if ($requiredFixtures.ContainsKey($name)) {
            $expected = $requiredFixtures[$name]
            $passedFixtures = @(Select-String -LiteralPath $log -Pattern '^test (\S+) \.\.\. ok\s*$' | ForEach-Object {
                $_.Matches[0].Groups[1].Value
            })
            $missing = @($expected | Where-Object { $passedFixtures -cnotcontains $_ })
            if ($name -eq 'desktop-history') {
                $unexpected = @($passedFixtures | Where-Object { $_ -cnotlike 'app::history_epoch_tests::*' })
            } else {
                $unexpected = @($passedFixtures | Where-Object { $expected -cnotcontains $_ })
            }
            $suiteReport['expectedFixtures'] = $expected
            $suiteReport['passedFixtures'] = $passedFixtures
            $suiteReport['missingFixtures'] = $missing
            $suiteReport['unexpectedFixtures'] = $unexpected
            if ($name -eq 'desktop-history') {
                # The prospective witness and actual after-shaping fixture can
                # have the same test names. Record the exact source bytes;
                # a passing name alone never identifies which path ran.
                $fixturePath = Join-Path $root 'crates/desktop/src/app_history_epoch_tests.rs'
                $suiteReport['fixtureSourceSha256'] = if (Test-Path -LiteralPath $fixturePath -PathType Leaf) {
                    (Get-FileHash -LiteralPath $fixturePath -Algorithm SHA256).Hash.ToLowerInvariant()
                } else { $null }
                $suiteReport['fixtureScope'] = 'Isolated temporary controller archive tests; inspect the pinned fixture source to identify capture versus after-shaping coverage.'
            }
            $suiteReport['passed'] = ($suiteReport.passed -and $ignoreCount -eq 0 -and
                $passedFixtures.Count -eq $passCount -and @($passedFixtures | Select-Object -Unique).Count -eq $passCount -and
                $missing.Count -eq 0 -and $unexpected.Count -eq 0 -and
                ($name -ne 'desktop-history' -or $null -ne $suiteReport.fixtureSourceSha256))
        }
        $report.suites += $suiteReport
        Write-Report
    }
    if ((Get-CleanRevision) -ne $commit) { throw 'Source changed while tests ran.' }
    $report.sourceUnchanged = $true
    $report.verdict = if ($report.suites.Count -eq 0 -or ($report.suites | Where-Object { -not $_.passed })) {
        'not-passed'
    } else { 'passed' }
} finally {
    foreach ($key in $oldEnv.Keys) {
        if ($null -eq $oldEnv[$key]) {
            # A null .NET setter can leave an empty variable in this process
            # on Windows. The decoder child fixture checks for presence.
            Remove-Item -LiteralPath "Env:$key" -ErrorAction SilentlyContinue
        } else {
            [Environment]::SetEnvironmentVariable($key, $oldEnv[$key], 'Process')
        }
    }
    Pop-Location
    $report.completedUtc = [DateTime]::UtcNow.ToString('o')
    Write-Report
}
if ($report.verdict -ne 'passed') { exit 1 }
