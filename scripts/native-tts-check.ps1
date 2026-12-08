<#
.SYNOPSIS
Runs only audited TTS fixtures, with real bundled FFmpeg and in-memory output.
No cloud account, online synthesis, physical audio or production config.
Run from a local git checkout with PowerShell 7 and the locked Cargo cache.
#>
[CmdletBinding()]
param([switch]$Release)

$ErrorActionPreference = 'Stop'
$root = (& git -C $PSScriptRoot rev-parse --show-toplevel).Trim()
if ($LASTEXITCODE) { throw 'Missing local git checkout' }
$head = (& git -C $root rev-parse HEAD).Trim()
if ($LASTEXITCODE -or $head -notmatch '^[0-9a-f]{40}$') { throw 'Could not resolve local HEAD' }
$work = Join-Path ([IO.Path]::GetTempPath()) ('danmaku-tts-check-' + [guid]::NewGuid().ToString('N'))
& git clone --local --quiet --no-checkout --no-hardlinks -- $root $work
if ($LASTEXITCODE) { throw 'Local clone failed' }
& git -C $work checkout --quiet --detach $head
if ($LASTEXITCODE) { throw 'Checkout of local HEAD failed' }
Write-Output "Isolated test worktree (retained for evidence): $work"
Write-Output "Local HEAD: $head"

$src = Join-Path $work 'crates/engine/src'
# Only this work order's files are taken from the pending tree. No user settings,
# ignored files, products or other apps are copied into the temporary checkout.
foreach ($file in 'audio.rs', 'ffmpeg.rs', 'wav.rs') {
    Copy-Item -LiteralPath (Join-Path $root "crates/engine/src/$file") -Destination $src
}
$fixture = 'crates/engine/tests/fixtures/native_pcm/tts_offline_probe.rs'
Copy-Item -LiteralPath (Join-Path $root $fixture) -Destination $src
foreach ($file in 'audio.rs', 'ffmpeg.rs', 'wav.rs', 'tts_offline_probe.rs') {
    $inputHash = (Get-FileHash -LiteralPath (Join-Path $src $file) -Algorithm SHA256).Hash
    Write-Output "Test source SHA-256 ($file): $inputHash"
}
[IO.File]::AppendAllText((Join-Path $src 'lib.rs'), ([Environment]::NewLine+"#[cfg(test)] mod tts_offline_probe;"+[Environment]::NewLine))

$ffmpeg = Join-Path $work 'crates/desktop/embedded/ffmpeg.exe'
$hash = (Get-FileHash -LiteralPath $ffmpeg -Algorithm SHA256).Hash
if ($hash -ne '8fb7ecc11f4f7a441ae7075a81c984289250b166e78dedf51900bbeb1a96ef4d') {
    throw "Unexpected tracked FFmpeg hash: $hash"
}
Write-Output "FFmpeg SHA-256: $hash"
$tests = @(
    'tts::dobao::tests::native_stream_sends_old_contract_and_validates_split_adts'
    'tts::dobao::tests::upstream_rate_limit_pauses_without_retry_and_redacts_error'
    'tts::dobao::tests::stalled_audio_fails_after_the_idle_timeout'
    'tts::fish::tests::pcm_stream_aligns_samples_and_starts_before_completion'
    'tts::fish::tests::saved_generation_options_reach_the_streaming_request'
    'tts::fish::tests::cancelling_parent_discards_already_buffered_audio'
    'tts::dots::tests::custom_post_stream_yields_before_http_completion'
    'tts::dots::tests::absolute_reference_refuses_legacy_service_before_synthesis'
    'tts::sovits::tests::standard_api_streams_without_hidden_weight_switches'
    'tts::sovits::tests::verified_atomic_extension_receives_per_request_weights'
    'tts::sovits::tests::atomic_mode_rejects_a_standard_server_without_posting_tts'
    'ffmpeg::tests::matching_pcm_s16_and_wav_keep_frame_order_gain_and_fragment_boundaries_without_a_process'
    'ffmpeg::tests::matching_pcm_matches_shipped_ffmpeg_for_all_s16_values'
    'ffmpeg::tests::matching_pcm_starts_before_eof_and_cancels_backpressure_without_a_decoder'
    'ffmpeg::tests::matching_stream_surfaces_provider_error_without_erasing_already_queued_progress'
    'ffmpeg::tests::other_rates_layouts_tempos_and_aac_still_require_a_real_decoder'
    'ffmpeg::tests::real_ffmpeg_begins_before_source_finishes'
    'ffmpeg::tests::disconnected_output_stops_a_backpressured_ffmpeg_pipeline'
    'wav::tests::declared_data_size_requires_whole_frames_but_streaming_sentinels_do_not'
    'playback::tests::offline_dots_job_streams_through_ffmpeg_and_completes'
    'playback::tests::gpt_bound_voice_and_direct_voice_send_identical_requests_without_fallback'
    'playback::tests::offline_bound_gpt_voice_uses_ready_gpt_default_with_visible_notice'
    'playback::tests::unconfigured_fish_or_doubao_binding_uses_ready_local_default'
    'playback::tests::cancelling_started_synthesis_never_contacts_default'
    'playback::tests::failed_target_synthesis_before_pcm_uses_default_once'
    'playback::tests::partial_pcm_from_bound_service_is_never_replayed_at_default'
    'playback::tests::skip_immediately_mutes_a_live_ffmpeg_stream'
    'playback::tests::output_test_uses_real_ffmpeg_without_voice_account_or_network'
    'tts_offline_probe::valid_fragmented_aac_reaches_memory_through_real_ffmpeg'
    'tts_offline_probe::unavailable_dots_binding_switches_to_local_gpt_and_outputs_exact_pcm_once'
)
# Process-local overrides only; never read/print credential variables.
$vars = @{
    'DANMAKUVOICE_TEST_FFMPEG' = $ffmpeg
    'HTTP_PROXY' = 'http://127.0.0.1:1'
    'HTTPS_PROXY' = 'http://127.0.0.1:1'
    'ALL_PROXY' = 'http://127.0.0.1:1'
    'NO_PROXY' = '127.0.0.1,localhost,::1'
}
$prior = @{}
Push-Location $work
try {
    foreach ($key in $vars.Keys) {
        $prior[$key] = [Environment]::GetEnvironmentVariable($key, 'Process')
        [Environment]::SetEnvironmentVariable($key, $vars[$key], 'Process')
    }
    $argsCargo = @('test', '--offline', '--locked', '-p', 'danmakuvoice-engine', '--lib', '--no-run', '--message-format=json')
    if ($Release) { $argsCargo += '--release' }
    $built = @(& cargo @argsCargo)
    if ($LASTEXITCODE) {
        $built | Where-Object { $_.StartsWith('{') } | ConvertFrom-Json | Where-Object { $_.reason -eq 'compiler-message' } | ForEach-Object { $_.message.rendered } | Write-Output
        throw 'Unable to build engine fixture test binary'
    }
    $binaries = @($built | Where-Object { $_.StartsWith('{') } | ConvertFrom-Json | Where-Object {
        $_.reason -eq 'compiler-artifact' -and $_.profile.test -and
        $_.target.name -eq 'danmakuvoice_engine' -and $_.executable
    } | Select-Object -ExpandProperty executable)
    if ($binaries.Count -ne 1 -or !(Test-Path -LiteralPath $binaries[0])) { throw 'Missing unambiguous engine test binary' }
    $exe = $binaries[0]
    $listed = @(& $exe --list --format terse --exact @tests)
    if ($LASTEXITCODE) { throw 'Unable to list exact test allowlist' }
    foreach ($test in $tests) {
        if ($listed -cnotcontains "$($test): test") { throw "Allowlisted test missing: $test" }
    }
    $result = @(& $exe --exact --test-threads=1 @tests)
    $exitCode = $LASTEXITCODE
    $result | Write-Output
    $summary = 'test result: ok. ' + $tests.Count + ' passed; 0 failed; 0 ignored'
    if ($exitCode -or !($result | Select-String -SimpleMatch $summary)) {
        throw 'Offline TTS gates incomplete'
    }
} finally {
    Pop-Location
    foreach ($key in $prior.Keys) {
        [Environment]::SetEnvironmentVariable($key, $prior[$key], 'Process')
    }
}
