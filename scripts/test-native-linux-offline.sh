#!/usr/bin/env bash
# This is a Linux *subset*, not release certification or Windows acceptance.
# Requires a populated, locked Cargo cache, ALSA development files,
# /usr/bin/ffmpeg and woff2_decompress. No display or sound device is needed.
set -euo pipefail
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
    app::preview_sounds:: app::preview_obs::tests::native_overlay_is_opt_in_listener_free_and_drops_with_the_profile
"${test_cmd[@]}" -p danmakuvoice-native --features qa-fixtures,native-receive-trial -- --test-threads=1 \
    rule_toggles:: overlay_settings:: navigation_tests:: lake_header:: bridge::lake_title_tests:: \
    native_login_trial_host::receive_actor_tests:: \
    obs_settings::transport_tests::overlay_ \
    obs_settings::transport_tests::wide_readability_slider_ \
    obs_settings::transport_tests::retry_after_sqlite_failure_
# Only local or simulated inputs. Never pass --include-ignored: this package
# also has an opt-in live audience test. Run just the two offline comparators.
engine=("${test_cmd[@]}" -p danmakuvoice-engine --features qa-fixtures --lib)
"${engine[@]}" -- --test-threads=1 audio::tests:: ffmpeg::tests:: live::tests:: \
    live_history::tests:: audience::tests:: bilibili::tests::stalled_room_ \
    playback::tests::clip_only_message_plays_without_a_tts_connection \
    playback::tests::managed_sound_plans_decode_their_frozen_pcm_after_replacement_and_removal
"${engine[@]}" -- --ignored --exact --test-threads=1 \
    ffmpeg::tests::matching_pcm_matches_shipped_ffmpeg_for_all_s16_values \
    ffmpeg::tests::native_stereo_to_mono_matches_ffmpeg_after_gain_for_wav_and_raw_pcm
echo 'Linux offline subset passed. Windows identity, actual IME, OBS capture and hardware remain unverified.'
