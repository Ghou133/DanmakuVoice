# C12 Fish: normal entry vs. IPC

Baseline: ff2747b; native starting point: 7726007. In PowerShell, from the repository root, reproduce without checking out or editing the old UI:

```powershell
$d = New-Item -Force -ItemType Directory target/c12-fish-02
git archive -o "$d/baseline.tar" ff2747b crates/desktop/ui
tar xf "$d/baseline.tar" -C "$d"
node --test --test-name-pattern="Fish account form|Fish add looks up|Fish generation settings" "$d/crates/desktop/ui/app-flow.test.mjs"
git grep -n fish-settings ff2747b -- crates/desktop/ui/app.js
```

The connection renderer emits service-fish (password). The connected add-voice renderer offers model ID/URL lookup and saves a voice name, not generation parameters. The three fish-settings references in app.js are the autosave allowlist, serialization and submission. None renders a form. The positive IPC test constructs its own form object. Thus the native UI does not introduce a generation editor that the baseline never exposed.

Fish settings are connection-scoped, not fields of a saved voice. The legacy get/save IPC still reads/writes the same SQLite settings. Production preparation loads them via fish_config_from_store; draft audition uses PreparedPlayback::from_store as well.

| Persisted field | Synthesis request |
|---|---|
| model | model HTTP header, **not** the voice ID |
| latency | JSON latency |
| temperature | JSON temperature |
| top_p | JSON top_p |
| volume_db | JSON prosody.volume (dB, not preset gain) |
| streaming | Retained for migration/round-trip; output always streams PCM |

Native acceptance: set TEMP and TMP to the absolute test directory above, and CARGO_TARGET_DIR to its build subdirectory. Run:

```text
cargo test --locked --offline -p danmakuvoice-native --features qa-fixtures c12_fish
cargo test --locked --offline -p danmakuvoice-desktop-core --features qa-audio-output fish_setup_uses_verified_login_and_remembers_nonsecret_options
cargo test --locked --offline -p danmakuvoice-engine --features qa-fixtures fish_settings_and_named_voices_survive_restart
```

The native fixture uses an ephemeral loopback HTTP server, synthetic credential, temporary SQLite, offscreen egui clicks and a memory PCM sink. It inspects actual request headers/body, verifies the returned samples and manual name, and holds a lookup open to observe client disconnect on cancellation. Cancellation cannot undo a save already committed: a retired successful reply triggers refresh rather than settling a replacement draft.
