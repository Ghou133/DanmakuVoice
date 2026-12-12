#requires -Version 7.0
# Scoped engineering checks, not a workspace or real-device acceptance run.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$OutputDirectory,
    [ValidateNotNullOrEmpty()]
    [ValidateSet('native-mixed','scene','engine-live','engine-transport','engine-audio','engine-ffmpeg','engine-history','engine-audience','desktop-history','desktop-rules','desktop-sounds','engine-sounds','desktop-settings','engine-routes','desktop-receive','desktop-chat','engine-chat')]
    [string[]]$Suite = @('native-mixed','scene','engine-live','engine-transport','engine-audio','engine-ffmpeg','engine-history','engine-audience','desktop-history','desktop-rules','desktop-sounds','engine-sounds','desktop-settings','engine-routes','desktop-receive','desktop-chat','engine-chat')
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
    'engine-audience' = @('-p', 'danmakuvoice-engine', '--lib', 'audience::tests::')
    'engine-history' = @('-p', 'danmakuvoice-engine', '--lib', 'live_history::')
    # Desktop controller epoch checks use temporary isolated profiles only.
    'desktop-chat' = @('-p','danmakuvoice-desktop-core','--features','qa-native-chat','--lib','chat_send::tests::')
    'engine-chat' = @('-p','danmakuvoice-engine','--lib','chat_send::tests::')
    'desktop-history' = @('-p', 'danmakuvoice-desktop-core', '--lib', 'app::history_epoch_tests::', '--', '--test-threads=1')
    'desktop-receive' = @('-p', 'danmakuvoice-desktop-core', '--features', 'native-receive-trial', '--lib', '--', '--test-threads=1', 'app::native_bili_qr::receive_trial::tests::', 'app::native_bili_qr::receive_authority_tests::')
    'desktop-rules' = @('-p', 'danmakuvoice-desktop-core', '--lib', 'preview_rule_toggles::')
    'desktop-sounds' = @('-p', 'danmakuvoice-desktop-core', '--lib', 'app::preview_sounds::')
    'engine-sounds' = @('-p', 'danmakuvoice-engine', '--lib', '--', '--test-threads=1',
        'playback::tests::clip_only_message_plays_without_a_tts_connection',
        'playback::tests::managed_sound_plans_decode_their_frozen_pcm_after_replacement_and_removal')
}
$requiredFixtures = @{
    'desktop-chat' = @(
        'app::chat_send::tests::account_changes_discard_async_results_and_invalidate'
        'app::chat_send::tests::busy_identity_mismatch_and_unavailable_emoticons_reject_preflight'
        'app::chat_send::tests::cached_preflight_accepts_valid_personal_and_live_text_item_ids'
        'app::chat_send::tests::console_flag_is_not_required_but_login_and_network_still_are'
        'app::chat_send::tests::console_mode_does_not_reject_a_current_accounts_result'
        'app::chat_send::tests::native_chat_rechecks_room_before_post_and_discards_a_late_acceptance'
        'app::chat_send::tests::package_source_warnings_are_visible_only_for_the_current_account'
        'app::chat_send::tests::partial_personal_read_failure_does_not_suppress_receive_session_retry'
        'app::chat_send::tests::pre_check_deadline_never_cuts_off_a_started_write'
        'app::chat_send::tests::refreshed_packages_expose_the_authenticated_owner_and_actual_own_room'
        'app::chat_send::tests::refreshed_personal_metadata_backfills_same_room_chat_and_stale_account_cannot_change_it'
        'app::chat_send::tests::send_payloads_require_confirmation_and_explicit_content'
        'app::chat_send::tests::success_does_not_fabricate_feed_and_failures_remain_visible'
    )
    'engine-chat' = @(
        'chat_send::tests::code_zero_filtering_and_uncertain_messages_never_report_success'
        'chat_send::tests::emote_send_refreshes_permission_and_posts_exact_platform_token'
        'chat_send::tests::emoticon_permissions_text_protocol_and_image_sources_are_explicit'
        'chat_send::tests::expired_personal_or_live_source_invalidates_the_entire_refresh'
        'chat_send::tests::fresh_length_limit_prevents_send_without_truncating'
        'chat_send::tests::identity_expiration_and_wbi_failure_never_send_or_fallback'
        'chat_send::tests::live_text_item_click_sends_original_text_as_a_separate_regular_message'
        'chat_send::tests::live_text_item_identity_survives_fresh_package_and_item_reordering'
        'chat_send::tests::locked_or_missing_live_items_never_send_a_write'
        'chat_send::tests::malformed_personal_identity_markup_and_images_are_rejected_or_filtered'
        'chat_send::tests::messages_use_platform_utf16_count_and_keep_content'
        'chat_send::tests::missing_removed_expired_or_too_long_personal_items_never_write_or_fallback'
        'chat_send::tests::package_cover_filters_preserve_the_named_package_without_a_fake_icon'
        'chat_send::tests::package_names_types_and_covers_use_the_official_component_fields'
        'chat_send::tests::partial_personal_or_live_source_failure_is_visible_without_silent_fallback'
        'chat_send::tests::personal_item_send_rechecks_actual_id_and_sends_original_markup_once'
        'chat_send::tests::personal_package_and_emote_counts_and_order_are_preserved'
        'chat_send::tests::personal_packages_use_exact_account_fields_and_keep_original_markup'
        'chat_send::tests::personal_send_failure_does_not_retry_or_switch_to_an_image_token'
        'chat_send::tests::plain_send_signs_only_query_preserves_form_and_uses_own_offline_room'
        'chat_send::tests::platform_package_counts_and_item_order_are_not_fixed_or_truncated'
        'chat_send::tests::platform_send_failure_is_not_success_and_message_is_redacted'
        'chat_send::tests::refresh_exposes_current_room_limit_and_platform_packs'
        'chat_send::tests::room_owner_and_current_account_are_reverified_before_write'
        'chat_send::tests::started_send_timeout_is_unknown_and_never_reported_as_not_sent'
    )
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
$requiredFixtures['desktop-receive'] = @(
    'app::native_bili_qr::receive_authority_tests::edited_room_retires_verified_owner_until_next_qr_and_rejects_stale_edits'
    'app::native_bili_qr::receive_authority_tests::late_room_edit_cannot_cross_stop_or_same_uid_account_replacement'
    'app::native_bili_qr::receive_authority_tests::saved_account_logout_honors_review_and_rolls_back_failed_storage'
    'app::native_bili_qr::receive_authority_tests::logout_of_running_room_closes_intake_and_retires_chat_history'
    'app::native_bili_qr::receive_authority_tests::a_late_stop_from_a_previous_connection_cannot_stop_the_same_room_again'
    'app::native_bili_qr::receive_authority_tests::viewing_room_tracks_playback_after_enabling_speech'
    'app::native_bili_qr::receive_authority_tests::saved_room_keeps_the_speaking_card_until_its_verified_pcm_finishes'
    'app::native_bili_qr::receive_authority_tests::native_receive_authority_checks_exact_current_ticket_and_saved_uid'
    'app::native_bili_qr::receive_authority_tests::native_receive_authority_requires_trial_role_and_room_verification'
    'app::native_bili_qr::receive_authority_tests::saved_account_confirmation_and_room_survive_window_close'
    'app::native_bili_qr::receive_trial::tests::abandoning_injected_start_keeps_the_same_transport_available_for_checked_stop'
    'app::native_bili_qr::receive_trial::tests::only_the_exact_current_verified_ticket_can_authorize_receive'
    'app::native_bili_qr::receive_trial::tests::ready_is_local_and_the_explicit_first_start_is_the_only_runner_dispatch'
    'app::native_bili_qr::receive_trial::tests::receive_page_projects_only_bounded_plain_text_counts_and_order'
    'app::native_bili_qr::receive_trial::tests::retry_handshake_keeps_existing_receive_history_eligible_until_terminal'
    'app::native_bili_qr::receive_trial::tests::stale_receipt_between_consent_and_dispatch_never_builds_transport_or_calls_runner'
    'app::native_bili_qr::receive_authority_tests::saved_account_enters_only_the_reviewed_room'
    'app::native_bili_qr::receive_authority_tests::retired_account_room_updates_cannot_read_the_next_archive'
    'app::native_bili_qr::receive_authority_tests::cancelled_account_room_start_releases_transport_and_allows_retry'
)
$requiredFixtures['desktop-settings'] = @(
    'native_profile::tests::saved_account_window_holds_the_writer_during_qr'
    'app::tests::explicit_disconnect_cancels_onboarding_finish_waiting_to_connect'
    'app::tests::onboarding_finish_cannot_claim_a_successor_session_in_the_same_room'
    'app::tests::finishing_setup_updates_only_the_current_running_room'
    'app::tests::onboarding_preferences_only_change_after_the_corresponding_write'
    'app::tests::n71c_native_bili_failed_sql_writes_do_not_publish_half_an_account_or_room'
    'native_profile::tests::saved_native_profile_reopens_settings_and_retires_restore_confirmations'
    'native_profile::tests::saved_native_profile_refuses_an_unowned_directory_before_opening_sqlite'
    'app::tests::switching_from_just_chat_to_speech_reuses_the_exact_running_controller'
    'app::preview_models::tests::saved_model_reference_repairs_legacy_rows_without_a_scanner_or_name_change'
    'app::preview_models::tests::model_voice_uses_exact_pair_and_commits_reference_and_default_together'
    'app::preview_presets::tests::remove_saved_default_rolls_back_a_binding_and_rejects_stale_confirmation'
    'app::preview_presets::tests::local_directory_is_revision_checked_and_survives_reopen'
    'app::preview_presets::tests::dots_reference_replacement_is_scoped_and_survives_reopen'
    'app::preview_bindings::tests::dictionary_voice_preserves_same_name_uid_and_readings_across_reopen'
    'app::preview_bindings::tests::viewer_alias_is_an_ordered_name_rule_and_rejects_stale_drafts'
    'app::preview_bindings::tests::viewer_card_saves_exact_identity_and_rejects_retired_cards'
    'app::preview_presets::tests::dots_add_saves_reference_and_first_default_atomically'
    'app::preview_presets::tests::empty_profile_local_connections_survive_reopen_and_reject_stale_or_duplicate_adds'
    'app::preview_obs::tests::isolated_obs_settings_match_legacy_validation_and_survive_sqlite_reopen'
    'app::preview_restore::tests::confirmation_applies_the_reviewed_bytes_and_rolls_back_failed_imports'
    'app::preview_restore::tests::stale_and_foreign_confirmations_leave_the_target_alone'
    'app::tests::diagnostics_report_returns_sanitized_summary_without_secrets'
    'app::tests::isolated_diagnostics_report_projects_only_status_codes'
)
$requiredFixtures['engine-routes'] = @(
    'playback::tests::cancelling_bound_preflight_never_contacts_default'
    'playback::tests::cancelling_started_synthesis_never_contacts_default'
    'playback::tests::empty_source_audio_before_pcm_uses_default'
    'playback::tests::clean_resampler_eof_before_pcm_uses_default'
    'playback::tests::clean_resampler_eof_after_silent_pcm_cannot_replay_previous_speech'
    'playback::tests::sound_before_failed_bound_voice_prevents_default_request'
    'playback::tests::partial_pcm_from_bound_service_is_never_replayed_at_default'
)
$matrix['desktop-settings'] = @('-p', 'danmakuvoice-desktop-core', '--lib', '--', '--exact', '--test-threads=1') + $requiredFixtures['desktop-settings']
$matrix['engine-routes'] = @('-p', 'danmakuvoice-engine', '--lib', '--', '--exact', '--test-threads=1') + $requiredFixtures['engine-routes']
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
if ($Suite -contains 'engine-ffmpeg' -or $Suite -contains 'engine-sounds' -or $Suite -contains 'engine-routes') {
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
        'DANMAKUVOICE_TEST_ISOLATE_HOST',
        'DANMAKUVOICE_DECODER_EXIT_PROBE', 'DANMAKUVOICE_CONSOLE_PROBE_CHILD') {
    $oldEnv[$key] = [Environment]::GetEnvironmentVariable($key, 'Process')
}
Push-Location -LiteralPath $root
try {
    $env:CARGO_NET_OFFLINE = 'true'
    $env:DANMAKUVOICE_TEST_ISOLATE_HOST = '1'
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
