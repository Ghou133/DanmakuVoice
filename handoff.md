# C12 Fish · Windows native lake panel

Base: detached a8fabef. Controller commits 4395128, 4fb2a77, 2cffff1; native wiring b2e8749; draft exit guard 07bdf05. No WebView changes.

## File ownership
- crates/native-shell/src/voices.rs, main.rs: lake entry, navigation, audition dispatch.
- crates/native-shell/src/fish_form.rs: masked key, model/name draft, explicit actions and discard confirmation.
- crates/native-shell/src/bridge.rs: actor commands, receipts, native pointer test.
- crates/desktop/src/native_fish.rs, app.rs, lib.rs: profile authorization, revision checks, verified credential storage, lookup and save.
- crates/desktop/src/preview_sounds.rs: transient Fish audition through existing scheduler; no preset inserted.
- crates/desktop-core/Cargo.toml, crates/engine/src/playback.rs, crates/engine/src/tts/fish.rs: QA loopback transport hooks.

## Offline evidence (relative to this file)
- ../check.txt: default Windows native target cargo check.
- ../denied.txt: offline temporary profile rejects verification before HTTP; connection table remains empty.
- ../c12-test.txt: native egui pointer press/release on real controls, worker plus temporary profile, synthetic key rejected (401) then accepted, lookup keeps edited name, paid-request shape sent only to loopback, memory callback samples exactly [-32768,-1024,0,8192,32767]/32768, independent SQLite connection reads no draft before save and exact name/model after, stale revision rejected.
- ../ancestry.txt: final HEAD, ancestor result and changed files.

Test scope: headless egui frames on Windows, not OS-level mouse automation. No live account, external service, physical sound output or deployment was tested.
