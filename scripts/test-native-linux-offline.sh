#!/usr/bin/env bash
# This is a Linux *subset*, not release certification or Windows acceptance.
# Requires a populated, locked Cargo cache, ALSA development files,
# /usr/bin/ffmpeg and woff2_decompress. No display or sound device is needed.
# Pass --soak to additionally run the two synthetic engine stress tests.
set -euo pipefail
if (( $# > 1 )) || [[ $# == 1 && $1 != --soak ]]; then
    echo "Usage: $0 [--soak]" >&2
    exit 2
fi
cd "$(dirname "$0")/.."
[[ $(uname -s) == Linux ]] || { echo 'This subset requires Linux.' >&2; exit 2; }
[[ -x /usr/bin/ffmpeg ]] || { echo 'Install the distribution ffmpeg package.' >&2; exit 2; }
command -v woff2_decompress >/dev/null || { echo 'Install the distribution woff2 package.' >&2; exit 2; }
export RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}" CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
scratch=$(mktemp -d "${TMPDIR:-/tmp}/dmv-qa.XXXXXXXX")
trap 'rmdir -- "$scratch" || echo "Check remaining test artifacts: $scratch" >&2' EXIT
export HOME="$scratch" TMPDIR="$scratch" TMP="$scratch" TEMP="$scratch" XDG_RUNTIME_DIR="$scratch"
export CARGO_NET_OFFLINE=true DANMAKUVOICE_TEST_FFMPEG=/usr/bin/ffmpeg
unset DANMAKUVOICE_DECODER_EXIT_PROBE DANMAKUVOICE_CONSOLE_PROBE_CHILD
test_cmd=(cargo test --offline --locked)
"${test_cmd[@]}" -p danmakuvoice-native-interaction -p danmaku-native-scene
"${test_cmd[@]}" -p danmakuvoice-desktop-core --lib -- --test-threads=1 \
    app::history_epoch_tests:: app::native_room::reading_marker_tests:: preview_rule_toggles:: \
    app::preview_sounds:: app::preview_obs::tests:: app::preview_bindings::tests:: \
    app::preview_models::tests:: app::preview_restore::tests:: \
    app::preview_presets::tests::dots_ app::preview_presets::tests::empty_profile_ \
    app::preview_presets::tests::local_directory_ app::preview_presets::tests::native_default_ \
    app::preview_presets::tests::ordinary_edit_ app::preview_presets::tests::remove_saved_default_ \
    app::preview_presets::tests::seed_and_edit_ app::preview_presets::tests::two_edits_
"${test_cmd[@]}" -p danmakuvoice-desktop-core --features native-receive-trial --lib -- --exact \
    app::native_bili_qr::receive_authority_tests::unavailable_credential_protection_never_publishes_simulated_account
# The separate preset credential and saved-session tests require the Windows
# store. Leave them intact and report their status separately on that OS.
"${test_cmd[@]}" -p danmakuvoice-native --features qa-fixtures,native-receive-trial -- --test-threads=1 \
    rule_toggles:: overlay_settings:: navigation_tests:: lake_header:: bridge::lake_title_tests:: \
    native_login_trial_host::receive_actor_tests:: \
    obs_settings::transport_tests::overlay_ \
    obs_settings::transport_tests::wide_readability_slider_ \
    obs_settings::transport_tests::retry_after_sqlite_failure_
# Only local or simulated inputs. Never pass --include-ignored: this package
# also has an opt-in live audience test. Only opt in by exact name.
engine=("${test_cmd[@]}" -p danmakuvoice-engine --features qa-fixtures --lib)
"${engine[@]}" -- --test-threads=1 audio::tests:: ffmpeg::tests:: live::tests:: \
    live_history::tests:: audience::tests:: bilibili::tests::stalled_room_ \
    playback::tests::clip_only_message_plays_without_a_tts_connection \
    playback::tests::managed_sound_plans_decode_their_frozen_pcm_after_replacement_and_removal
"${engine[@]}" -- --ignored --exact --test-threads=1 \
    ffmpeg::tests::matching_pcm_matches_shipped_ffmpeg_for_all_s16_values \
    ffmpeg::tests::native_stereo_to_mono_matches_ffmpeg_after_gain_for_wav_and_raw_pcm
if [[ ${1:-} == --soak ]]; then
    DANMAKUVOICE_SOAK_SECONDS=120 "${engine[@]}" -- --ignored --exact --nocapture --test-threads=1 \
        live::tests::synthetic_ingress_rule_decode_ab live::tests::synthetic_receive_only_soak
fi
echo 'Linux offline subset passed. Windows identity, actual IME, OBS capture and hardware remain unverified.'
